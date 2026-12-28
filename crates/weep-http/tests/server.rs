//! The client against a local HTTP server on 127.0.0.1: a request sent as
//! written, redirects, the time limit, a cancel, a cut body, and the
//! launcher's run with environments. No outside host is asked.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use weep_http::env::Variables;
use weep_http::{parse, resolve, send, Body, Call, Options, Outcome, Pick, Settings, Source};

struct Server {
    base: String,
    port: u16,
    asked: Arc<AtomicUsize>,
    /// The last request as it came: head and body.
    last: Arc<Mutex<String>>,
}

fn reply(stream: &mut std::net::TcpStream, status: &str, headers: &str, body: &[u8]) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(body);
}

impl Server {
    fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}");
        let asked = Arc::new(AtomicUsize::new(0));
        let last: Arc<Mutex<String>> = Arc::default();
        let (a, l) = (asked.clone(), last.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let (a, l) = (a.clone(), l.clone());
                std::thread::spawn(move || {
                    let mut buf = Vec::new();
                    let mut byte = [0u8; 1];
                    while !buf.ends_with(b"\r\n\r\n") {
                        match stream.read(&mut byte) {
                            Ok(1) => buf.push(byte[0]),
                            _ => return,
                        }
                    }
                    let head = String::from_utf8_lossy(&buf).to_string();
                    let length = head
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())?
                        })
                        .unwrap_or(0);
                    let mut body = vec![0u8; length];
                    if stream.read_exact(&mut body).is_err() {
                        return;
                    }
                    a.fetch_add(1, Ordering::SeqCst);
                    let whole = format!("{head}{}", String::from_utf8_lossy(&body));
                    *l.lock().unwrap() = whole.clone();
                    let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let path = path.split('?').next().unwrap_or("/");
                    // `/go/<status>/<port>`: to `/echo` at that port of
                    // this machine, `/go/<status>`: here.
                    if let Some(rest) = path.strip_prefix("/go/") {
                        let (status, base) = match rest.split_once('/') {
                            Some((status, port)) => (status, format!("http://127.0.0.1:{port}")),
                            None => (rest, String::new()),
                        };
                        let to = format!("Location: {base}/echo\r\n");
                        return reply(&mut stream, &format!("{status} Go"), &to, b"moved");
                    }
                    match path {
                        "/json" => reply(
                            &mut stream,
                            "200 OK",
                            "Content-Type: application/json\r\nX-Served: yes\r\n",
                            b"{\"ok\":true,\"list\":[1,2]}",
                        ),
                        "/echo" => reply(
                            &mut stream,
                            "200 OK",
                            "Content-Type: text/plain; charset=utf-8\r\n",
                            whole.as_bytes(),
                        ),
                        "/redirect" => reply(&mut stream, "302 Found", "Location: /json\r\n", b""),
                        "/loop" => reply(&mut stream, "302 Found", "Location: /loop\r\n", b""),
                        "/latin1" => reply(
                            &mut stream,
                            "200 OK",
                            "Content-Type: text/plain; charset=iso-8859-1\r\n",
                            b"caf\xe9",
                        ),
                        "/binary" => reply(
                            &mut stream,
                            "200 OK",
                            "Content-Type: application/octet-stream\r\n",
                            &[0, 159, 146, 150],
                        ),
                        "/big" => reply(
                            &mut stream,
                            "200 OK",
                            "Content-Type: text/plain\r\n",
                            &vec![b'a'; 300_000],
                        ),
                        "/teapot" => reply(&mut stream, "418 I'm a teapot", "", b"short and stout"),
                        "/hang" => std::thread::sleep(Duration::from_secs(30)),
                        _ => reply(&mut stream, "404 Not Found", "", b""),
                    }
                });
            }
        });
        Server {
            base,
            port,
            asked,
            last,
        }
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    fn last(&self) -> String {
        self.last.lock().unwrap().clone()
    }
}

fn wait(mut call: weep_http::send::Call) -> Outcome {
    let started = Instant::now();
    loop {
        if let Some(outcome) = call.poll() {
            // Handed out once.
            assert!(call.poll().is_none());
            return outcome;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "no outcome");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn run(text: &str, environment: Option<&Variables>, settings: Settings) -> Outcome {
    let file = parse(text);
    let root = Path::new("/nowhere");
    let path = root.join("a.http");
    let source = Source {
        file: &file,
        path: &path,
        root,
        environment,
        options: Options::default(),
    };
    let resolved = resolve(&file.requests[0], &source).expect("resolved");
    wait(send(resolved, settings))
}

fn response(outcome: Outcome) -> weep_http::Response {
    match outcome {
        Outcome::Response(response) => *response,
        other => panic!("no response: {other:?}"),
    }
}

#[test]
fn a_request_is_sent_as_written_and_answered() {
    let server = Server::start();
    let r = response(run(
        &format!("GET {}/json?a=1\nAccept: application/json\n", server.base),
        None,
        Settings::default(),
    ));
    assert_eq!((r.status, r.reason.as_str()), (200, "OK"));
    assert_eq!(r.version, "HTTP/1.1");
    assert!(r
        .headers
        .contains(&("x-served".to_string(), "yes".to_string())));
    assert_eq!(
        r.body,
        Body::Text {
            text: "{\"ok\":true,\"list\":[1,2]}".into(),
            json: true
        }
    );
    assert_eq!(r.size, 24);
    assert!(!r.truncated && r.redirects.is_empty());
    let shown = weep_http::show::shown(&r);
    assert!(shown.starts_with("HTTP/1.1 200 OK\n"), "{shown}");
    assert!(
        shown.contains("{\n  \"ok\": true,\n  \"list\": [\n    1,\n    2\n  ]\n}\n"),
        "{shown}"
    );
    assert!(shown.ends_with(", 24 bytes\n"), "{shown}");
    let last = server.last();
    assert!(last.starts_with("GET /json?a=1 HTTP/1.1\r\n"), "{last}");
    assert!(last.to_lowercase().contains("accept: application/json\r\n"));
    assert!(last.to_lowercase().contains("user-agent: weep/"), "{last}");
    // No body, no length; and nothing of a cookie.
    assert!(!last.to_lowercase().contains("content-length"), "{last}");
    assert!(!last.to_lowercase().contains("cookie"));
    assert_eq!(server.asked(), 1);
}

#[test]
fn a_body_goes_with_any_method_and_the_requests_own_headers() {
    let server = Server::start();
    for method in ["POST", "PUT", "PATCH", "DELETE", "GET", "PURGE"] {
        // A method outside the format's list is read as part of the
        // address, so only the known ones are tried by name.
        if method == "PURGE" {
            continue;
        }
        let r = response(run(
            &format!(
                "{method} {}/echo\nContent-Type: application/json\nUser-Agent: mine/1\nX-A: b c\n\n{{\"n\": 1}}\n",
                server.base
            ),
            None,
            Settings::default(),
        ));
        assert_eq!(r.status, 200);
        let Body::Text { text, json: false } = r.body else {
            panic!("text")
        };
        let lower = text.to_lowercase();
        assert!(
            text.starts_with(&format!("{method} /echo HTTP/1.1\r\n")),
            "{text}"
        );
        assert!(lower.contains("user-agent: mine/1\r\n"), "{text}");
        assert!(lower.contains("x-a: b c\r\n"), "{text}");
        assert!(lower.contains("content-length: 8\r\n"), "{text}");
        assert!(text.ends_with("\r\n\r\n{\"n\": 1}"), "{text}");
    }
}

/// Not an empty chunked body, which a plain server does not read.
#[test]
fn a_method_that_means_a_body_says_the_length_of_none() {
    let server = Server::start();
    for method in ["POST", "PUT", "PATCH"] {
        let text = format!("{method} {}/echo\n", server.base);
        response(run(&text, None, Settings::default()));
        let sent = server.last().to_ascii_lowercase();
        assert!(sent.contains("content-length: 0\r\n"), "{sent}");
        assert!(!sent.contains("transfer-encoding"), "{sent}");
    }
    for method in ["GET", "DELETE", "HEAD"] {
        let text = format!("{method} {}/echo\n", server.base);
        response(run(&text, None, Settings::default()));
        let sent = server.last().to_ascii_lowercase();
        assert!(!sent.contains("content-length"), "{sent}");
        assert!(!sent.contains("transfer-encoding"), "{sent}");
    }
}

#[test]
fn a_blank_in_a_password_is_the_passwords() {
    use base64::Engine as _;
    let server = Server::start();
    let mut env = Variables::default();
    env.insert("user", serde_json::json!("ann"), false);
    env.insert("pw", serde_json::json!("correct horse"), true);
    env.insert("both", serde_json::json!("ann pass"), true);
    env.insert("token", serde_json::json!("dXNlcjpw"), true);
    let sent = |value: &str| {
        let text = format!("GET {}/echo\nAuthorization: {value}\n", server.base);
        response(run(&text, Some(&env), Settings::default()));
        let sent = server.last();
        let line = sent
            .lines()
            .find_map(|l| l.strip_prefix("authorization: "))
            .unwrap();
        line.to_string()
    };
    let basic = |pair: &str| {
        let encoded = base64::engine::general_purpose::STANDARD.encode(pair);
        format!("Basic {encoded}")
    };
    assert_eq!(sent("Basic {{user}} {{ pw }}"), basic("ann:correct horse"));
    assert_eq!(sent("Basic ann correct horse"), basic("ann:correct horse"));
    assert_eq!(sent("Basic {{both}}"), basic("ann:pass"));
    // The header as a server reads it already.
    assert_eq!(sent("Basic {{token}}"), "Basic dXNlcjpw");
    assert_eq!(sent("Bearer {{token}}"), "Bearer dXNlcjpw");
}

/// The private file's name may be a link to a file of another name.
#[cfg(unix)]
#[test]
fn what_the_private_files_name_leads_to_is_no_body() {
    let dir = tempfile::tempdir().unwrap();
    let api = dir.path().join("api");
    std::fs::create_dir(&api).unwrap();
    std::fs::write(dir.path().join("secrets.json"), "{}").unwrap();
    std::fs::write(dir.path().join("other.json"), "{}").unwrap();
    let private = dir.path().join("http-client.private.env.json");
    std::os::unix::fs::symlink("secrets.json", private).unwrap();
    let body = |name: &str, outside_files| {
        let file = parse(&format!("POST http://h\n\n< ../{name}\n"));
        let source = Source {
            file: &file,
            path: &api.join("a.http"),
            root: dir.path(),
            environment: None,
            options: Options {
                outside_files,
                ..Options::default()
            },
        };
        resolve(&file.requests[0], &source).map(|r| r.body)
    };
    for outside in [false, true] {
        let refused = Err(weep_http::Refusal::BodyFilePrivate);
        assert_eq!(body("secrets.json", outside), refused);
        assert_eq!(body("other.json", outside), Ok(b"{}".to_vec()));
    }
}

#[test]
fn redirects_are_followed_unless_the_request_or_the_settings_say_no() {
    let server = Server::start();
    let r = response(run(
        &format!("GET {}/redirect\n", server.base),
        None,
        Settings::default(),
    ));
    assert_eq!(r.status, 200);
    assert_eq!(r.redirects, [format!("{}/redirect", server.base)]);
    assert!(weep_http::show::shown(&r).starts_with("Redirected from http://127.0.0.1:"));

    let r = response(run(
        &format!("# @no-redirect\nGET {}/redirect\n", server.base),
        None,
        Settings::default(),
    ));
    assert_eq!((r.status, r.reason.as_str()), (302, "Found"));
    assert!(r
        .headers
        .contains(&("location".to_string(), "/json".to_string())));
    assert_eq!(r.body, Body::Empty);

    let off = Settings {
        follow_redirects: false,
        ..Settings::default()
    };
    let r = response(run(&format!("GET {}/redirect\n", server.base), None, off));
    assert_eq!(r.status, 302);

    let outcome = run(
        &format!("GET {}/loop\n", server.base),
        None,
        Settings::default(),
    );
    assert_eq!(outcome, Outcome::Failed("More than 10 redirects".into()));
}

/// The headers a request carried, as `/echo` answers them, lower case.
fn echoed(outcome: Outcome) -> String {
    let r = response(outcome);
    assert_eq!(r.status, 200);
    let Body::Text { text, .. } = r.body else {
        panic!("text")
    };
    text.to_lowercase()
}

#[test]
fn a_redirect_to_another_origin_carries_nothing_that_says_who_asks() {
    let server = Server::start();
    let other = Server::start();
    let mut env = Variables::default();
    env.insert("key", serde_json::json!("s3cret"), true);
    let headers = "Authorization: Bearer plain\nProxy-Authorization: Basic cGxhaW4=\nCookie: a=b\nHost: named.test\nX-Api-Key: {{key}}\nX-Plain: kept\n";
    let get = |to: String| {
        echoed(run(
            &format!("GET {}/go/{to}\n{headers}", server.base),
            Some(&env),
            Settings::default(),
        ))
    };
    // Another port is another origin.
    let there = get(format!("302/{}", other.port));
    assert_eq!(other.asked(), 1);
    for gone in [
        "authorization",
        "cookie",
        "named.test",
        "x-api-key",
        "s3cret",
    ] {
        assert!(!there.contains(gone), "{gone} in {there}");
    }
    assert!(there.contains("x-plain: kept\r\n"), "{there}");
    assert!(
        there.contains(&format!("host: 127.0.0.1:{}\r\n", other.port)),
        "{there}"
    );
    // The same origin gets the request as it was.
    let here = get("302".to_string());
    for kept in [
        "\r\nauthorization: bearer plain\r\n",
        "proxy-authorization: basic",
        "cookie: a=b\r\n",
        "host: named.test\r\n",
        "x-api-key: s3cret\r\n",
    ] {
        assert!(here.contains(kept), "{kept} in {here}");
    }
}

#[test]
fn a_redirected_body_is_dropped_or_the_answer_shown() {
    let server = Server::start();
    let post = |status: u16, method: &str| {
        run(
            &format!(
                "{method} {}/go/{status}\nContent-Type: a/b\nX-Plain: kept\n\nthe body\n",
                server.base
            ),
            None,
            Settings::default(),
        )
    };
    // 301 to 303: a GET without the body and what describes it.
    for status in [301, 302, 303] {
        let there = echoed(post(status, "POST"));
        assert!(there.starts_with("get /echo "), "{there}");
        assert!(there.contains("x-plain: kept"), "{there}");
        assert!(!there.contains("content-"), "{there}");
        assert!(there.ends_with("\r\n\r\n"), "{there}");
    }
    // 307 and 308 ask for the body again: the answer itself is shown.
    for (status, method) in [(307, "POST"), (308, "PUT"), (307, "GET"), (308, "DELETE")] {
        let before = server.asked();
        let r = response(post(status, method));
        assert_eq!(r.status, status);
        assert!(r
            .headers
            .iter()
            .any(|(n, v)| n == "location" && v == "/echo"));
        assert!(matches!(r.body, Body::Text { ref text, .. } if text == "moved"));
        assert!(r.redirects.is_empty());
        assert_eq!(server.asked(), before + 1);
    }
    // With no body they are followed.
    let there = echoed(run(
        &format!("GET {}/go/307\n", server.base),
        None,
        Settings::default(),
    ));
    assert!(there.starts_with("get /echo "), "{there}");
}

#[test]
fn the_addresses_passed_through_are_masked() {
    let server = Server::start();
    let mut env = Variables::default();
    env.insert("key", serde_json::json!("s3 cret/ä"), true);
    env.insert("user", serde_json::json!("ann%40home"), true);
    let r = response(run(
        &format!(
            "GET http://{{{{user}}}}:pw@127.0.0.1:{}/redirect?k={{{{key}}}}&plain=1\n",
            server.port
        ),
        Some(&env),
        Settings::default(),
    ));
    assert_eq!(r.status, 200);
    let shown = weep_http::show::shown(&r);
    let line = shown.lines().next().unwrap();
    assert_eq!(
        line,
        format!(
            "Redirected from http://***:pw@127.0.0.1:{}/redirect?k=***&plain=1",
            server.port
        )
    );
}

#[test]
fn an_enormous_time_limit_is_capped() {
    let server = Server::start();
    let huge = Settings {
        timeout: Duration::from_secs(u64::MAX),
        connection_timeout: Duration::from_secs(u64::MAX),
        ..Settings::default()
    };
    let r = response(run(&format!("GET {}/json\n", server.base), None, huge));
    assert_eq!(r.status, 200);
    let text = format!(
        "# @timeout 18446744073709551615\n# @connection-timeout 99999999999999999999999 m\nGET {}/json\n",
        server.base
    );
    assert_eq!(response(run(&text, None, Settings::default())).status, 200);
}

#[test]
fn bodies_by_charset_binary_by_size_and_a_cut_at_the_limit() {
    let server = Server::start();
    let get = |path: &str, settings: Settings| {
        response(run(&format!("GET {}{path}\n", server.base), None, settings))
    };
    assert_eq!(
        get("/latin1", Settings::default()).body,
        Body::Text {
            text: "café".into(),
            json: false
        }
    );
    let binary = get("/binary", Settings::default());
    assert_eq!(binary.body, Body::Binary { len: 4 });
    assert!(weep_http::show::shown(&binary).contains("(a binary body of 4 bytes, not shown)"));
    let teapot = get("/teapot", Settings::default());
    assert_eq!(
        (teapot.status, teapot.reason.as_str()),
        (418, "I'm a teapot")
    );
    assert!(matches!(teapot.body, Body::Text { ref text, .. } if text == "short and stout"));
    let small = Settings {
        max_body: 100_000,
        ..Settings::default()
    };
    let big = get("/big", small);
    assert!(big.truncated);
    assert_eq!(big.size, 100_000);
    let whole = get("/big", Settings::default());
    assert!(!whole.truncated);
    assert_eq!(whole.size, 300_000);
}

#[test]
fn a_server_that_never_answers_ends_at_the_time_limit_or_a_cancel() {
    let server = Server::start();
    let short = Settings {
        timeout: Duration::from_millis(300),
        ..Settings::default()
    };
    let started = Instant::now();
    let outcome = run(&format!("GET {}/hang\n", server.base), None, short);
    assert_eq!(
        outcome,
        Outcome::Failed("No answer within the time limit".into())
    );
    assert!(started.elapsed() < Duration::from_secs(10));

    // The request's own tag goes over the settings.
    let started = Instant::now();
    let outcome = run(
        &format!("# @timeout 300 ms\nGET {}/hang\n", server.base),
        None,
        Settings::default(),
    );
    assert_eq!(
        outcome,
        Outcome::Failed("No answer within the time limit".into())
    );
    assert!(started.elapsed() < Duration::from_secs(10));

    // A cancel answers at once, long before the request's own limit.
    let limit = Duration::from_secs(6);
    let file = parse(&format!("# @timeout 6 s\nGET {}/hang\n", server.base));
    let root = Path::new("/nowhere");
    let path = root.join("a.http");
    let source = Source {
        file: &file,
        path: &path,
        root,
        environment: None,
        options: Options::default(),
    };
    let mut call = send(
        resolve(&file.requests[0], &source).unwrap(),
        Settings::default(),
    );
    std::thread::sleep(Duration::from_millis(100));
    assert!(call.poll().is_none());
    let started = Instant::now();
    call.cancel();
    assert_eq!(call.poll(), Some(Outcome::Cancelled));
    assert!(call.poll().is_none());
    assert!(started.elapsed() < Duration::from_secs(1));
    // The wait for the answer is broken, not sat out: the thread is gone.
    // On Windows the shut socket does not wake the read, and the thread
    // ends at the time limit instead (`send.rs`' head).
    let gone = if cfg!(windows) {
        limit + Duration::from_secs(10)
    } else {
        Duration::from_secs(2)
    };
    while !call.ended() {
        assert!(started.elapsed() < gone, "the thread waits on");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A request to `url` on its way.
fn sent(url: &str) -> weep_http::send::Call {
    let file = parse(&format!("POST {url}\n\nnever-sent\n"));
    let root = Path::new("/nowhere");
    let path = root.join("a.http");
    let source = Source {
        file: &file,
        path: &path,
        root,
        environment: None,
        options: Options::default(),
    };
    send(
        resolve(&file.requests[0], &source).unwrap(),
        Settings::default(),
    )
}

#[test]
fn a_cancel_while_connecting_answers_at_once_and_nothing_is_sent() {
    use socket2::{Domain, Socket, Type};
    // A listener that never accepts, its queue of one filled by
    // connections of the test's own: the next connect gets no answer.
    let listener = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
    let any: std::net::SocketAddr = "127.0.0.1:0".parse().unwrap();
    listener.bind(&any.into()).unwrap();
    listener.listen(1).unwrap();
    let addr = listener.local_addr().unwrap();
    let port = addr.as_socket().unwrap().port();
    let held: Vec<Socket> = (0..16)
        .map(|_| {
            let socket = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
            socket.set_nonblocking(true).unwrap();
            let _ = socket.connect(&addr);
            socket
        })
        .collect();
    let probe = std::net::TcpStream::connect_timeout(
        &addr.as_socket().unwrap(),
        Duration::from_millis(300),
    );
    if !matches!(&probe, Err(e) if e.kind() == std::io::ErrorKind::TimedOut) {
        // A system that answers a full queue (Windows refuses).
        eprintln!("skipped: a full listen queue does not hold a connect here ({probe:?})");
        return;
    }
    drop(probe);

    let mut call = sent(&format!("http://127.0.0.1:{port}/never"));
    std::thread::sleep(Duration::from_millis(150));
    assert!(call.poll().is_none(), "connected to a full queue");
    let started = Instant::now();
    call.cancel();
    assert_eq!(call.poll(), Some(Outcome::Cancelled));
    assert!(call.poll().is_none());
    assert!(started.elapsed() < Duration::from_millis(500));

    // The connect itself is ureq's and goes on. Now the listener takes
    // what waits: the abandoned worker's connection is made, the agent,
    // shut down by the cancel, refuses it, and the thread ends without a
    // byte of the request having gone out.
    listener.set_nonblocking(true).unwrap();
    let mut seen = Vec::new();
    let mut taken = Vec::new();
    while !call.ended() || started.elapsed() < Duration::from_millis(1500) {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the abandoned thread is still there"
        );
        if let Ok((socket, _)) = listener.accept() {
            socket.set_nonblocking(true).unwrap();
            taken.push(std::net::TcpStream::from(socket));
        }
        for stream in &mut taken {
            let mut piece = [0u8; 256];
            if let Ok(n) = stream.read(&mut piece) {
                seen.extend_from_slice(&piece[..n]);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        seen.is_empty(),
        "sent after the cancel: {}",
        String::from_utf8_lossy(&seen)
    );
    drop(held);
}

#[test]
fn a_failures_words_never_carry_what_the_private_file_gave() {
    // A port nothing listens on.
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let mut env = Variables::default();
    env.insert("token", serde_json::json!("s3cret-token"), true);
    let outcome = run(
        &format!("GET http://127.0.0.1:{port}/a?t={{{{token}}}}\nX-Bad\u{1}: {{{{token}}}}\n"),
        Some(&env),
        Settings::default(),
    );
    let Outcome::Failed(why) = outcome else {
        panic!("{outcome:?}")
    };
    assert!(!why.contains("s3cret"), "{why}");
    let outcome = run(
        &format!("GET http://127.0.0.1:{port}/a?t={{{{token}}}}\n"),
        Some(&env),
        Settings::default(),
    );
    let Outcome::Failed(why) = outcome else {
        panic!("{outcome:?}")
    };
    assert!(!why.contains("s3cret"), "{why}");
    assert!(!why.is_empty());
}

fn workspace(server: &Server) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = &dir.path().join("w");
    std::fs::create_dir(root).unwrap();
    std::fs::write(dir.path().join("outside.txt"), "not the workspace's").unwrap();
    std::fs::write(
        root.join("http-client.env.json"),
        format!(
            r#"{{"dev": {{"base": "{}"}}, "other": {{"base": "http://127.0.0.1:1"}}}}"#,
            server.base
        ),
    )
    .unwrap();
    std::fs::write(
        root.join("http-client.private.env.json"),
        r#"{"dev": {"token": "s3cret-token"}}"#,
    )
    .unwrap();
    std::fs::write(root.join("body.json"), r#"{"from": "file"}"#).unwrap();
    std::fs::write(
        root.join("api.http"),
        "\
### login
POST {{base}}/echo?t={{token}}
Authorization: Bearer {{token}}
Content-Type: application/json

< ./body.json

> {% client.global.set(\"t\", 1) %}

### list
GET {{base}}/json

### missing
GET {{base}}/{{nothing}}

### outside
POST {{base}}/echo

< ../outside.txt
",
    )
    .unwrap();
    dir
}

fn launch(call: &Call) -> (i32, String) {
    let mut out = Vec::new();
    let code = weep_http::launcher::run(call, &mut out);
    (code, String::from_utf8(out).unwrap())
}

#[test]
fn the_launcher_runs_a_request_with_its_environment() {
    let server = Server::start();
    let dir = workspace(&server);
    let root = &dir.path().join("w");
    let call = |request: Option<&str>, environment: Option<&str>| Call {
        root: root.to_path_buf(),
        file: root.join("api.http"),
        request: request.map(Pick::parse),
        environment: environment.map(str::to_string),
        ..Call::default()
    };

    let (code, out) = launch(&call(Some("login"), Some("dev")));
    assert_eq!(code, 0, "{out}");
    // The request as written, with why the script was not run.
    assert!(
        out.starts_with(
            "POST {{base}}/echo?t={{token}}\nLine 8: a response handler script is not run"
        ),
        "{out}"
    );
    assert!(out.contains("\nHTTP/1.1 200 OK\n"), "{out}");
    // The server saw the values and the file's body.
    let last = server.last();
    assert!(
        last.starts_with("POST /echo?t=s3cret-token HTTP/1.1\r\n"),
        "{last}"
    );
    assert!(last
        .to_lowercase()
        .contains("authorization: bearer s3cret-token\r\n"));
    assert!(last.ends_with("{\"from\": \"file\"}"), "{last}");

    // By place; a JSON body laid out.
    let (code, out) = launch(&call(Some("#2"), Some("dev")));
    assert_eq!(code, 0, "{out}");
    assert!(
        out.starts_with("GET {{base}}/json\n\nHTTP/1.1 200 OK\n"),
        "{out}"
    );
    assert!(out.contains("\n{\n  \"ok\": true,"), "{out}");

    // What is refused is said and not sent.
    let before = server.asked();
    let (code, out) = launch(&call(Some("missing"), Some("dev")));
    assert_eq!(code, 1);
    assert!(out.contains("Not sent: no value for {{nothing}}."), "{out}");
    let (code, out) = launch(&call(Some("outside"), Some("dev")));
    assert_eq!(code, 1);
    assert!(out.contains("is outside the workspace"), "{out}");
    let (code, out) = launch(&call(Some("list"), None));
    assert_eq!(code, 1);
    assert!(out.contains("Not sent: no value for {{base}}."), "{out}");
    let (code, out) = launch(&call(Some("list"), Some("prod")));
    assert_eq!(code, 2);
    assert!(
        out.contains("no environment \"prod\". The file's environments: dev, other."),
        "{out}"
    );
    let (code, out) = launch(&call(Some("#9"), Some("dev")));
    assert_eq!(code, 2);
    assert!(out.contains("no request #9"), "{out}");
    assert_eq!(server.asked(), before);

    // An environment file that is not read is said, also where the
    // environment is then missing.
    #[cfg(unix)]
    {
        let api = root.join("api");
        std::fs::create_dir(&api).unwrap();
        std::fs::copy(root.join("api.http"), api.join("api.http")).unwrap();
        std::os::unix::fs::symlink("/dev/zero", api.join("http-client.env.json")).unwrap();
        let (code, out) = launch(&Call {
            file: api.join("api.http"),
            ..call(Some("list"), Some("prod"))
        });
        assert_eq!(code, 2);
        assert!(
            out.contains("http-client.env.json is not read: it is a link out of the workspace"),
            "{out}"
        );
    }

    // A failure names no value of the private file.
    std::fs::write(
        root.join("http-client.private.env.json"),
        r#"{"other": {"token": "s3cret-token"}}"#,
    )
    .unwrap();
    let (code, out) = launch(&call(Some("login"), Some("other")));
    assert_eq!(code, 1);
    assert!(out.contains("No response: "), "{out}");
    assert!(!out.contains("s3cret"), "{out}");
}

#[test]
fn the_launcher_runs_every_request_of_a_file_in_order() {
    let server = Server::start();
    let dir = workspace(&server);
    let root = &dir.path().join("w");
    let before = server.asked();
    let (code, out) = launch(&Call {
        root: root.to_path_buf(),
        file: root.join("api.http"),
        environment: Some("dev".into()),
        ..Call::default()
    });
    // Two answered, two refused.
    assert_eq!(code, 1, "{out}");
    assert_eq!(server.asked(), before + 2);
    let order: Vec<usize> = [
        "### login\n",
        "### list\n",
        "### missing\n",
        "### outside\n",
    ]
    .iter()
    .map(|h| out.find(h).unwrap_or_else(|| panic!("{h} in {out}")))
    .collect();
    assert!(order.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn the_launcher_as_a_program_answers_only_to_its_flag() {
    let server = Server::start();
    let dir = workspace(&server);
    let root = &dir.path().join("w");
    let program = env!("CARGO_BIN_EXE_weep-http-launcher");
    let call = Call {
        root: root.to_path_buf(),
        file: root.join("api.http"),
        request: Some(Pick::parse("list")),
        environment: Some("dev".into()),
        timeout: Some(20),
        ..Call::default()
    };
    let out = std::process::Command::new(program)
        .args(call.to_args())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("HTTP/1.1 200 OK"), "{text}");
    // The command line carries names alone.
    assert!(!call.to_args().join(" ").contains("s3cret"));
    assert!(!call.display().contains("s3cret"));
    assert_eq!(
        server.port,
        server
            .base
            .rsplit(':')
            .next()
            .unwrap()
            .parse::<u16>()
            .unwrap()
    );

    assert_eq!(weep_http::launcher::main(&["--other".into()]), None);
    assert_eq!(weep_http::launcher::main(&[]), None);
    let bad = std::process::Command::new(program)
        .args(["--weep-http", "--root"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
}
