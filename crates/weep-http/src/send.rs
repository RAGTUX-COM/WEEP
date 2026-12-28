//! The sender: a resolved request on a worker thread, answered through
//! [`Call::poll`].
//!
//! One request, one connection, nothing kept: no cookie jar, no history,
//! no connection pool across calls. HTTP/1.1 through `ureq`, TLS through
//! rustls as the rest of the workspace: the bundled roots, or with
//! [`Settings::ca_file`] that file's authorities and the system's own;
//! [`Settings::verify_certificates`] off sends without the check (the
//! launcher sets it only from the private environment file).
//!
//! Redirects are followed here ([`run`]), so that another origin gets
//! neither who asks nor a value of the private environment file.
//!
//! A cancelled call answers [`Outcome::Cancelled`] at once and shuts its
//! agent down (`ureq::Agent::shutdown`): a wait for the TLS handshake,
//! the response's head or the body's next piece ends there, and so does
//! the thread. Not on Windows, where the shut socket was seen not to wake
//! the read: the caller is answered at once there too, and the thread ends
//! at the request's time limit, its result dropped. A name being resolved
//! and a TCP connect on its way cannot be broken (the socket is ureq's):
//! that worker is abandoned, its result dropped, and it ends at the
//! connection's time limit, or when the connection is made, which the
//! shut agent then refuses, so nothing of the request is sent.

use crate::resolve::Resolved;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ureq::http;

/// How a request is sent; a request's own tags go over the two times.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The wait for the response and its body.
    pub timeout: Duration,
    /// The wait for the connection.
    pub connection_timeout: Duration,
    /// Whether a 3xx answer is followed (a request's `@no-redirect` turns
    /// it off for that request).
    pub follow_redirects: bool,
    /// The most of a body that is read; the rest is left and said.
    pub max_body: u64,
    /// A PEM file of certificate authorities trusted beside the system's
    /// own (the user's `weep.http.caFile`); without one the bundled roots.
    pub ca_file: Option<PathBuf>,
    /// Off: the server's certificate is not checked at all.
    pub verify_certificates: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            timeout: Duration::from_secs(60),
            connection_timeout: Duration::from_secs(60),
            follow_redirects: true,
            max_body: 16 * 1024 * 1024,
            ca_file: None,
            verify_certificates: true,
        }
    }
}

/// The most redirects followed.
pub const MAX_REDIRECTS: u32 = 10;

/// The longest a request waits for its connection or its answer, whatever
/// a tag or the settings say: a clock cannot be read past its end.
pub const MAX_WAIT: Duration = Duration::from_secs(24 * 60 * 60);

/// A response's body as it can be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Empty,
    /// Text by the response's charset.
    Text {
        text: String,
        /// Whether it is JSON by the content type or by its text.
        json: bool,
    },
    /// Anything else: its size alone.
    Binary {
        len: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    /// `HTTP/1.1`.
    pub version: String,
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub body: Body,
    /// From the start of the send to the body's last byte.
    pub elapsed: Duration,
    /// The body's bytes as read (after any gzip is undone).
    pub size: u64,
    /// Whether the body went past [`Settings::max_body`] and was cut.
    pub truncated: bool,
    /// The addresses passed through before this answer, already masked.
    pub redirects: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Response(Box<Response>),
    /// Why not, in words already masked.
    Failed(String),
    Cancelled,
}

/// A request on its way.
pub struct Call {
    answer: Receiver<Outcome>,
    cancelled: Arc<AtomicBool>,
    /// The worker's agent once it has one, for a cancel to shut down.
    agent: Arc<Mutex<Option<ureq::Agent>>>,
    worker: Option<std::thread::JoinHandle<()>>,
    done: bool,
}

impl Call {
    /// The outcome once there is one; `None` while it is on its way and
    /// after it was handed out.
    pub fn poll(&mut self) -> Option<Outcome> {
        if self.done {
            return None;
        }
        let outcome = if self.cancelled.load(Ordering::SeqCst) {
            Outcome::Cancelled
        } else {
            match self.answer.try_recv() {
                Ok(outcome) => outcome,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    Outcome::Failed("The request's thread ended or could not start".into())
                }
            }
        };
        self.done = true;
        Some(outcome)
    }

    /// Stops waiting: the next [`Call::poll`] answers
    /// [`Outcome::Cancelled`], and the response, if one comes, is dropped.
    /// The agent is shut down, which ends a wait on its connection at
    /// once (on Windows at the time limit) and keeps a connection still
    /// being made from carrying the request.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let agent = self.agent.lock().ok().and_then(|mut slot| slot.take());
        if let Some(agent) = agent {
            agent.shutdown();
        }
    }

    /// Whether the worker's thread has ended.
    pub fn ended(&self) -> bool {
        self.worker.as_ref().is_none_or(|w| w.is_finished())
    }

    /// Waits for the outcome, asking `stop` meanwhile.
    pub fn wait(mut self, stop: &dyn Fn() -> bool) -> Outcome {
        loop {
            if let Some(outcome) = self.poll() {
                return outcome;
            }
            if stop() {
                self.cancel();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Sends `request` on a thread of its own.
pub fn send(request: Resolved, settings: Settings) -> Call {
    send_on(request, settings, |work| {
        std::thread::Builder::new()
            .name("weep-http".into())
            .spawn(work)
    })
}

type Work = Box<dyn FnOnce() + Send>;

/// [`send`] on the thread `spawn` starts. Where it starts none the answer's
/// sender goes with the work, and [`Call::poll`] says so.
fn send_on(
    request: Resolved,
    settings: Settings,
    spawn: impl FnOnce(Work) -> std::io::Result<std::thread::JoinHandle<()>>,
) -> Call {
    let (tx, answer) = channel();
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = cancelled.clone();
    let agent: Arc<Mutex<Option<ureq::Agent>>> = Arc::default();
    let slot = agent.clone();
    let spawned = spawn(Box::new(move || {
        let outcome = match run(&request, &settings, &flag, &slot) {
            Ok(response) => Outcome::Response(Box::new(response)),
            Err(why) => Outcome::Failed(request.mask(&why)),
        };
        let _ = tx.send(outcome);
    }));
    Call {
        answer,
        cancelled,
        agent,
        done: false,
        worker: spawned.ok(),
    }
}

/// How to get past a certificate WEEP refuses, said after why.
const CERTIFICATE_WAYS: &str = "If the authority is your own, name its certificate (a PEM file) \
     in weep.http.caFile in your settings. For a development host you trust, \
     \"SSLConfiguration\": {\"verifyHostCertificate\": false} in the chosen environment of \
     http-client.private.env.json sends the request without the check";

/// Why rustls refused, in words a user can act on.
fn tls_words(error: &rustls::Error) -> String {
    use rustls::CertificateError as C;
    let why = match error {
        rustls::Error::InvalidCertificate(C::UnknownIssuer) => {
            "The server's certificate is signed by no authority WEEP trusts \
             (it is self-signed, or its authority is a private one)"
                .to_string()
        }
        rustls::Error::InvalidCertificate(C::NotValidForName)
        | rustls::Error::InvalidCertificate(C::NotValidForNameContext { .. }) => {
            "The server's certificate is for another host name than the address's".to_string()
        }
        rustls::Error::InvalidCertificate(C::Expired)
        | rustls::Error::InvalidCertificate(C::ExpiredContext { .. }) => {
            "The server's certificate has expired".to_string()
        }
        rustls::Error::InvalidCertificate(C::NotValidYet)
        | rustls::Error::InvalidCertificate(C::NotValidYetContext { .. }) => {
            "The server's certificate is not valid yet (is this machine's clock right?)".to_string()
        }
        rustls::Error::InvalidCertificate(other) => {
            format!("The server's certificate is refused: {other:?}")
        }
        other => return format!("No encrypted connection could be made: {other}"),
    };
    format!("{why}. {CERTIFICATE_WAYS}")
}

/// The file `weep.http.caFile` names: `~/` is the user's home, and a
/// relative path none, since a request runs in the workspace and must not
/// take an authority from it.
fn ca_path(file: &Path, home: Option<&Path>) -> Result<PathBuf, String> {
    if let Ok(rest) = file.strip_prefix("~") {
        return match home.filter(|home| home.is_absolute()) {
            Some(home) => Ok(home.join(rest)),
            None => Err("and this user has no home folder".into()),
        };
    }
    if !file.is_absolute() {
        return Err("which is not a whole path: start it with / or ~/".into());
    }
    Ok(file.to_path_buf())
}

/// The authorities of a PEM file with the system's own roots, or why the
/// file gives none.
fn roots(file: &Path) -> Result<ureq::tls::RootCerts, String> {
    let said = |why: String| format!("weep.http.caFile names {}, {why}", file.display());
    let path = ca_path(file, std::env::home_dir().as_deref()).map_err(said)?;
    let pem = std::fs::read(path).map_err(|e| said(format!("which could not be read: {e}")))?;
    let mut certs: Vec<ureq::tls::Certificate<'static>> = ureq::tls::parse_pem(&pem)
        .filter_map(|item| match item {
            Ok(ureq::tls::PemItem::Certificate(cert)) => Some(cert),
            _ => None,
        })
        .collect();
    if certs.is_empty() {
        return Err(said("which holds no certificate in PEM form".into()));
    }
    // The system's own beside them: ureq takes one list, and the bundled
    // roots are no certificates to put in it.
    for cert in rustls_native_certs::load_native_certs().certs {
        certs.push(ureq::tls::Certificate::from_der(cert.as_ref()).to_owned());
    }
    Ok(ureq::tls::RootCerts::from(certs))
}

/// What WEEP names itself where the request names no `User-Agent`.
fn user_agent() -> String {
    format!("weep/{}", env!("CARGO_PKG_VERSION"))
}

fn words(error: &ureq::Error) -> String {
    match error {
        ureq::Error::Timeout(_) => "No answer within the time limit".into(),
        ureq::Error::HostNotFound => "The host was not found".into(),
        ureq::Error::ConnectionFailed => "The connection failed".into(),
        ureq::Error::Rustls(e) => tls_words(e),
        // The handshake's refusal comes inside an I/O error.
        ureq::Error::Io(e) if e.get_ref().is_some_and(|inner| inner.is::<rustls::Error>()) => {
            let inner = e.get_ref().and_then(|i| i.downcast_ref::<rustls::Error>());
            inner.map_or_else(|| e.to_string(), tls_words)
        }
        ureq::Error::Io(e) => match e.kind() {
            std::io::ErrorKind::ConnectionRefused => {
                "The connection was refused: nothing listens at that address".into()
            }
            _ => format!("The connection failed: {e}"),
        },
        ureq::Error::TooManyRedirects => {
            format!("More than {MAX_REDIRECTS} redirects")
        }
        ureq::Error::BadUri(_) | ureq::Error::Http(_) => {
            "The address or a header is not one a request can carry".into()
        }
        other => other.to_string(),
    }
}

/// Whether two addresses have one origin: the scheme, the host and the
/// port are the same.
fn same_origin(a: &url::Url, b: &url::Url) -> bool {
    a.scheme() == b.scheme()
        && a.host() == b.host()
        && a.port_or_known_default() == b.port_or_known_default()
}

/// Whether header `name` stays with the host the request named: it says
/// who is asking, or which host is asked.
fn stays_with_its_host(name: &str) -> bool {
    ["authorization", "proxy-authorization", "cookie", "host"]
        .iter()
        .any(|kept| name.eq_ignore_ascii_case(kept))
}

/// Whether header `name` describes a request's body.
fn of_the_body(name: &str) -> bool {
    name.get(..8)
        .is_some_and(|start| start.eq_ignore_ascii_case("content-"))
        || name.eq_ignore_ascii_case("transfer-encoding")
}

/// `request` with `left` as its time for everything.
fn limited<B: ureq::AsSendBody>(
    agent: &ureq::Agent,
    request: http::Request<B>,
    left: Duration,
) -> http::Request<B> {
    agent
        .configure_request(request)
        .timeout_global(Some(left))
        .build()
}

/// Where an answer leads: the address of its `Location` against the one
/// asked, for the statuses a client follows and an `http` or `https`
/// address. `None`: the answer itself is shown.
fn leads_to(asked: &str, status: u16, location: Option<&http::HeaderValue>) -> Option<url::Url> {
    if !matches!(status, 301 | 302 | 303 | 307 | 308) {
        return None;
    }
    let location = String::from_utf8_lossy(location?.as_bytes()).into_owned();
    let mut next = url::Url::parse(asked).ok()?.join(&location).ok()?;
    next.set_fragment(None);
    (matches!(next.scheme(), "http" | "https") && next.has_host()).then_some(next)
}

fn run(
    request: &Resolved,
    settings: &Settings,
    cancelled: &AtomicBool,
    slot: &Mutex<Option<ureq::Agent>>,
) -> Result<Response, String> {
    let follow = settings.follow_redirects && !request.no_redirect;
    let mut tls = ureq::tls::TlsConfig::builder();
    if !settings.verify_certificates {
        tls = tls.disable_verification(true);
    } else if let Some(file) = &settings.ca_file {
        tls = tls.root_certs(roots(file)?);
    }
    let timeout = request.timeout.unwrap_or(settings.timeout).min(MAX_WAIT);
    let connection_timeout = request
        .connection_timeout
        .unwrap_or(settings.connection_timeout)
        .min(MAX_WAIT);
    // The redirects are followed here, not by ureq, which carries every
    // header but two to whatever host an answer names.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .allow_non_standard_methods(true)
        .timeout_connect(Some(connection_timeout))
        .timeout_recv_response(Some(timeout))
        .timeout_per_read(Some(timeout))
        .user_agent(user_agent())
        .max_idle_connections(0)
        .tls_config(tls.build())
        .build()
        .into();
    // Handed to the call, whose cancel shuts it down; a cancel that came
    // before this sends nothing.
    if let Ok(mut slot) = slot.lock() {
        *slot = Some(agent.clone());
    }

    let started = Instant::now();
    // The whole, its redirects among it.
    let whole = timeout + connection_timeout;
    let mut method = request.method.clone();
    let mut address = request.url.clone();
    // The address names the host; `Content-Length` is the body's.
    let mut headers: Vec<(&str, &str, bool)> = request
        .headers
        .iter()
        .enumerate()
        .filter(|(_, (name, _))| !name.eq_ignore_ascii_case("content-length"))
        .map(|(ix, (name, value))| (name.as_str(), value.as_str(), request.private_header(ix)))
        .collect();
    let mut body = request.body.as_slice();
    let mut redirects = Vec::new();
    let mut response = loop {
        if cancelled.load(Ordering::SeqCst) {
            return Err("Cancelled".into());
        }
        let left = whole.saturating_sub(started.elapsed());
        if left.is_zero() {
            return Err(words(&ureq::Error::Timeout(ureq::Timeout::Global)));
        }
        let mut builder = http::Request::builder()
            .method(method.as_str())
            .uri(address.as_str());
        for (name, value, _) in &headers {
            builder = builder.header(*name, *value);
        }
        // A method that means a body says its length, 0 too: without one
        // ureq sends an empty chunked body, which not every server reads.
        let sends = !body.is_empty() || matches!(method.as_str(), "POST" | "PUT" | "PATCH");
        let answered = if !sends {
            builder
                .body(())
                .map_err(ureq::Error::Http)
                .and_then(|r| agent.run(limited(&agent, r, left)))
        } else {
            builder
                .body(body)
                .map_err(ureq::Error::Http)
                .and_then(|r| agent.run(limited(&agent, r, left)))
        };
        let response = answered.map_err(|e| words(&e))?;
        if !follow {
            break response;
        }
        let status = response.status().as_u16();
        let Some(next) = leads_to(&address, status, response.headers().get("location")) else {
            break response;
        };
        let asks = matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS" | "TRACE");
        if matches!(status, 307 | 308) && (!asks || !body.is_empty()) {
            // The same request again, body and all, somewhere else: not
            // without the user. The answer is shown.
            break response;
        }
        if redirects.len() as u32 >= MAX_REDIRECTS {
            return Err(words(&ureq::Error::TooManyRedirects));
        }
        if matches!(status, 301..=303) {
            // As curl and browsers do: what is sent on is a question.
            if !matches!(method.as_str(), "GET" | "HEAD") {
                method = "GET".into();
            }
            body = &[];
            headers.retain(|(name, _, _)| !of_the_body(name));
        }
        // To another origin (`https` to `http` of one host is one) goes
        // nothing that says who asks and nothing the private file gave.
        if !url::Url::parse(&address).is_ok_and(|from| same_origin(&from, &next)) {
            headers.retain(|(name, _, private)| !private && !stays_with_its_host(name));
        }
        redirects.push(request.mask(&address));
        address = next.into();
    };
    if cancelled.load(Ordering::SeqCst) {
        return Err("Cancelled".into());
    }

    let version = format!("{:?}", response.version());
    let status = response.status();
    let headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(n, v)| {
            (
                n.as_str().to_string(),
                String::from_utf8_lossy(v.as_bytes()).into_owned(),
            )
        })
        .collect();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    // The body, a piece at a time, so a cancel or the limit stops it.
    let mut bytes = Vec::new();
    let mut truncated = false;
    {
        let mut reader = response.body_mut().as_reader();
        let mut piece = [0u8; 64 * 1024];
        loop {
            if cancelled.load(Ordering::SeqCst) {
                return Err("Cancelled".into());
            }
            match reader.read(&mut piece) {
                Ok(0) => break,
                Ok(n) => {
                    let room = (settings.max_body as usize).saturating_sub(bytes.len());
                    if n > room {
                        bytes.extend_from_slice(&piece[..room]);
                        truncated = true;
                        break;
                    }
                    bytes.extend_from_slice(&piece[..n]);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => {
                    return Err(match e.kind() {
                        std::io::ErrorKind::TimedOut => "No answer within the time limit".into(),
                        _ => format!("The body could not be read: {e}"),
                    })
                }
            }
        }
    }
    let elapsed = started.elapsed();
    let size = bytes.len() as u64;
    Ok(Response {
        version,
        status: status.as_u16(),
        reason: status.canonical_reason().unwrap_or("").to_string(),
        headers,
        body: body_of(bytes, &content_type),
        elapsed,
        size,
        truncated,
        redirects,
    })
}

/// A content type's essence and charset, lower case.
fn content_type(value: &str) -> (String, Option<String>) {
    let mut parts = value.split(';');
    let essence = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    let charset = parts.find_map(|p| {
        let (key, v) = p.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| v.trim().trim_matches('"').to_ascii_lowercase())
    });
    (essence, charset)
}

fn is_json(essence: &str) -> bool {
    essence == "application/json" || essence.ends_with("+json")
}

fn is_text(essence: &str) -> bool {
    essence.starts_with("text/")
        || is_json(essence)
        || essence.ends_with("+xml")
        || matches!(
            essence,
            "application/xml"
                | "application/javascript"
                | "application/ecmascript"
                | "application/x-www-form-urlencoded"
                | "application/graphql"
                | "application/x-ndjson"
                | "application/yaml"
                | "application/x-yaml"
                | "application/toml"
                | "application/sql"
        )
}

/// A body's bytes as what is shown: text by the content type's charset
/// (UTF-8 where it names none or one the Encoding Standard does not know;
/// what the charset cannot read replaced), a body of no type as text when
/// it is UTF-8 without a NUL, anything else by its size.
pub fn body_of(bytes: Vec<u8>, content_type_value: &str) -> Body {
    if bytes.is_empty() {
        return Body::Empty;
    }
    let (essence, charset) = content_type(content_type_value);
    let textual = if essence.is_empty() {
        !bytes.contains(&0) && std::str::from_utf8(&bytes).is_ok()
    } else {
        is_text(&essence)
    };
    if !textual {
        return Body::Binary {
            len: bytes.len() as u64,
        };
    }
    // The charset's own table (`encoding_rs`, the names and tables of
    // the Encoding Standard, so `iso-8859-1` is windows-1252 as a browser
    // reads it); a byte order mark goes over the header, as there.
    let encoding = charset
        .as_deref()
        .and_then(|label| encoding_rs::Encoding::for_label(label.as_bytes()))
        .unwrap_or(encoding_rs::UTF_8);
    let text = encoding.decode(&bytes).0.into_owned();
    let json = is_json(&essence) || (essence.is_empty() && crate::show::is_json(&text));
    Body::Text { text, json }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_is_text_by_its_type_and_charset() {
        assert_eq!(body_of(Vec::new(), "text/plain"), Body::Empty);
        assert_eq!(
            body_of(b"caf\xe9".to_vec(), "text/plain; charset=ISO-8859-1"),
            Body::Text {
                text: "café".into(),
                json: false
            }
        );
        assert_eq!(
            body_of("café".as_bytes().to_vec(), "text/html; charset=\"utf-8\""),
            Body::Text {
                text: "café".into(),
                json: false
            }
        );
        assert_eq!(
            body_of(b"{\"a\":1}".to_vec(), "application/problem+json"),
            Body::Text {
                text: "{\"a\":1}".into(),
                json: true
            }
        );
        // The other charsets by their own tables; a byte order mark first.
        let text = |bytes: &[u8], kind: &str| match body_of(bytes.to_vec(), kind) {
            Body::Text { text, .. } => text,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            text(b"\x93caf\xe9\x94 \x80", "text/plain; charset=windows-1252"),
            "\u{201c}café\u{201d} €"
        );
        assert_eq!(
            text(b"\x82\xb1\x82\xf1", "text/plain; charset=Shift_JIS"),
            "こん"
        );
        assert_eq!(
            text(b"\xc7\xd1\xb1\xdb", "text/html;charset=euc-kr"),
            "한글"
        );
        assert_eq!(
            text(b"\xff\xfeh\x00i\x00", "text/plain; charset=utf-16"),
            "hi"
        );
        assert_eq!(
            text(b"\xef\xbb\xbfhi", "text/plain; charset=iso-8859-1"),
            "hi"
        );
        assert_eq!(text(b"\xd0\x9f", "text/plain; charset=no-such"), "П");
        assert_eq!(text(b"a\xffb", "text/plain"), "a\u{fffd}b");
        // No type: JSON by its text, text by its bytes.
        assert!(matches!(
            body_of(b"[1]".to_vec(), ""),
            Body::Text { json: true, .. }
        ));
        assert!(matches!(
            body_of(b"hi".to_vec(), ""),
            Body::Text { json: false, .. }
        ));
        assert_eq!(body_of(vec![0, 1, 2], ""), Body::Binary { len: 3 });
        assert_eq!(
            body_of(b"\x89PNG".to_vec(), "image/png"),
            Body::Binary { len: 4 }
        );
        assert_eq!(
            body_of(b"PK\x03\x04".to_vec(), "application/octet-stream"),
            Body::Binary { len: 4 }
        );
    }

    /// A machine out of threads: an outcome, not a wait without an end.
    #[test]
    fn a_thread_that_cannot_start_is_a_failure() {
        let file = crate::parse("GET http://127.0.0.1:9/\n");
        let source = crate::Source {
            file: &file,
            path: Path::new("/w/a.http"),
            root: Path::new("/w"),
            environment: None,
            options: crate::Options::default(),
        };
        let request = crate::resolve(&file.requests[0], &source).unwrap();
        let none = |_: Work| Err(std::io::Error::other("no more threads"));
        let mut call = send_on(request, Settings::default(), none);
        assert!(matches!(call.poll(), Some(Outcome::Failed(_))));
        assert_eq!(call.poll(), None);
        assert!(call.ended());
    }

    #[test]
    fn a_ca_file_is_named_from_the_home_or_whole() {
        let home = Path::new(if cfg!(windows) { "C:\\u" } else { "/home/u" });
        let path = |text: &str| ca_path(Path::new(text), Some(home));
        assert_eq!(path("~/ca/a.pem"), Ok(home.join("ca/a.pem")));
        let whole = home.join("a.pem");
        assert_eq!(ca_path(&whole, None), Ok(whole.clone()));
        for relative in ["ca.pem", "./ca.pem", "~u/ca.pem", "../ca.pem"] {
            assert!(path(relative).unwrap_err().contains("not a whole path"));
        }
        assert!(ca_path(Path::new("~/a"), None)
            .unwrap_err()
            .contains("no home folder"));
        assert!(roots(Path::new("ca.pem"))
            .unwrap_err()
            .starts_with("weep.http.caFile names ca.pem, which is not a whole path"));
    }

    #[test]
    fn where_an_answer_leads() {
        let to = |asked: &str, status, location: &str| {
            let value = http::HeaderValue::from_str(location).unwrap();
            leads_to(asked, status, Some(&value)).map(String::from)
        };
        assert_eq!(to("http://h/a/b?c", 302, "d#e").unwrap(), "http://h/a/d");
        assert_eq!(to("http://u:p@h/a", 301, "/x").unwrap(), "http://u:p@h/x");
        assert_eq!(to("http://u:p@h/a", 303, "//i/x").unwrap(), "http://i/x");
        for (status, location) in [
            (300, "/x"),
            (304, "/x"),
            (302, "file:///x"),
            (302, "ws://h/"),
        ] {
            assert_eq!(to("http://h/", status, location), None);
        }
        assert_eq!(leads_to("http://h/", 302, None), None);
        let same = |a: &str, b: &str| {
            same_origin(&url::Url::parse(a).unwrap(), &url::Url::parse(b).unwrap())
        };
        assert!(same("http://H/a", "http://h:80/b") && same("https://h/", "https://h:443/"));
        assert!(!same("http://h/", "https://h/") && !same("https://h/", "http://h/"));
        assert!(!same("http://h/", "http://h:81/") && !same("http://h/", "http://a.h/"));
    }
}
