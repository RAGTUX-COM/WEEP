//! The server: one a WEEP process, on 127.0.0.1 and a port the system
//! picks, with a bearer token made at its start. Each workspace that
//! registers gets a path of its own, `/mcp/<key>` with a random key, so the
//! URL a workspace's terminals are given reaches that workspace's
//! connections and no other.
//!
//! A thread accepts; each connection is served on a thread of its own, a
//! tool call blocking it until the host answers. Checked on every request:
//! the token, the `Host` header (loopback names only) and, where a browser
//! sends one, the `Origin` (loopback only), so a web page can neither reach
//! it nor rebind a name to it.

use crate::host::Host;
use crate::http::{read_request, write_response, ReadError, Request, Response};
use crate::permission::Permissions;
use crate::rpc;
use crate::tools::{Context, Results};
use std::collections::HashMap;
use std::io::{self, BufReader};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::Duration;

/// How long a prompt waits for the user (estimate: long enough to read a
/// statement, short of a client's own time limit).
pub const ASK_TIMEOUT: Duration = Duration::from_secs(120);

/// A connection with no request for this long is closed.
const IDLE: Duration = Duration::from_secs(600);

/// The environment variables a workspace's terminals get.
pub const URL_VAR: &str = "WEEP_MCP_URL";
pub const TOKEN_VAR: &str = "WEEP_MCP_TOKEN";

/// The path the routes are under.
const PREFIX: &str = "/mcp";

/// A workspace's part of the server.
pub struct Route {
    host: Arc<dyn Host>,
    results: Mutex<Results>,
}

struct Shared {
    token: String,
    port: u16,
    routes: Mutex<HashMap<String, Arc<Route>>>,
    permissions: RwLock<Permissions>,
    ask_timeout: RwLock<Duration>,
    stopped: AtomicBool,
}

pub struct Server {
    shared: Arc<Shared>,
}

/// `bytes` random bytes as hex, from the system's generator.
pub fn random_hex(bytes: usize) -> io::Result<String> {
    let mut buffer = vec![0u8; bytes];
    getrandom::fill(&mut buffer).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(buffer.iter().map(|b| format!("{b:02x}")).collect())
}

/// Equal, in a time that does not tell where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Whether a `Host` header names this machine's loopback.
fn loopback_host(value: &str) -> bool {
    let host = match value.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or_default(),
        None => value.rsplit_once(':').map_or(value, |(host, _)| host),
    };
    matches!(
        host.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1"
    )
}

/// Whether an `Origin` header is a page on this machine's loopback.
fn loopback_origin(value: &str) -> bool {
    let rest = value
        .strip_prefix("http://")
        .or_else(|| value.strip_prefix("https://"));
    rest.is_some_and(loopback_host)
}

impl Server {
    /// Listens on 127.0.0.1 at a port the system picks.
    pub fn start(permissions: Permissions) -> io::Result<Server> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared {
            token: random_hex(32)?,
            port,
            routes: Mutex::new(HashMap::new()),
            permissions: RwLock::new(permissions),
            ask_timeout: RwLock::new(ASK_TIMEOUT),
            stopped: AtomicBool::new(false),
        });
        let accepting = shared.clone();
        thread::Builder::new()
            .name("weep-mcp".into())
            .spawn(move || accept(listener, accepting))?;
        Ok(Server { shared })
    }

    pub fn port(&self) -> u16 {
        self.shared.port
    }

    pub fn token(&self) -> &str {
        &self.shared.token
    }

    /// A workspace's URL.
    pub fn url(&self, key: &str) -> String {
        format!("http://127.0.0.1:{}{PREFIX}/{key}", self.shared.port)
    }

    /// The variables a workspace's terminal is given.
    pub fn env(&self, key: &str) -> Vec<(String, String)> {
        vec![
            (URL_VAR.to_string(), self.url(key)),
            (TOKEN_VAR.to_string(), self.shared.token.clone()),
        ]
    }

    /// Serves a workspace: returns the key of its path.
    pub fn register(&self, host: Arc<dyn Host>) -> io::Result<String> {
        let key = random_hex(12)?;
        let route = Arc::new(Route {
            host,
            results: Mutex::new(Results::default()),
        });
        if let Ok(mut routes) = self.shared.routes.lock() {
            routes.insert(key.clone(), route);
        }
        Ok(key)
    }

    /// A workspace is gone: its path answers no more.
    pub fn unregister(&self, key: &str) {
        if let Ok(mut routes) = self.shared.routes.lock() {
            routes.remove(key);
        }
    }

    pub fn set_permissions(&self, permissions: Permissions) {
        if let Ok(mut held) = self.shared.permissions.write() {
            *held = permissions;
        }
    }

    pub fn set_ask_timeout(&self, timeout: Duration) {
        if let Ok(mut held) = self.shared.ask_timeout.write() {
            *held = timeout;
        }
    }
}

impl Drop for Server {
    /// Stops: the accepting thread ends (woken by a connection of its own),
    /// and each open connection ends at its next request.
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        if let Ok(mut routes) = self.shared.routes.lock() {
            routes.clear();
        }
        let _ = TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, self.shared.port)),
            Duration::from_secs(1),
        );
    }
}

fn accept(listener: TcpListener, shared: Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.stopped.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else {
            continue;
        };
        let shared = shared.clone();
        let _ = thread::Builder::new()
            .name("weep-mcp-connection".into())
            .spawn(move || serve(stream, shared));
    }
}

fn serve(stream: TcpStream, shared: Arc<Shared>) {
    let _ = stream.set_read_timeout(Some(IDLE));
    let _ = stream.set_nodelay(true);
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    loop {
        let request = match read_request(&mut reader) {
            Ok(request) => request,
            Err(ReadError::Bad(status, words)) => {
                let _ = write_response(&mut writer, &Response::text(status, words), true);
                return;
            }
            Err(ReadError::Closed | ReadError::Io(_)) => return,
        };
        if shared.stopped.load(Ordering::SeqCst) {
            return;
        }
        let response = answer(&shared, &request);
        if write_response(&mut writer, &response, request.close).is_err() || request.close {
            return;
        }
    }
}

/// The answer to one request.
fn answer(shared: &Shared, request: &Request) -> Response {
    if !request.header("host").is_some_and(loopback_host) {
        return Response::text(403, "this server answers only on 127.0.0.1");
    }
    if request
        .header("origin")
        .is_some_and(|o| !loopback_origin(o))
    {
        return Response::text(403, "no web page may reach this server");
    }
    let token = request
        .header("authorization")
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or_default();
    if !same(token.trim().as_bytes(), shared.token.as_bytes()) {
        return Response::text(
            401,
            "a bearer token is needed: WEEP gives it in WEEP_MCP_TOKEN",
        )
        .with("WWW-Authenticate", "Bearer");
    }
    let path = request.path.split('?').next().unwrap_or_default();
    let route = {
        let Ok(routes) = shared.routes.lock() else {
            return Response::text(500, "the server is broken");
        };
        match path.strip_prefix(PREFIX) {
            Some("" | "/") if routes.len() == 1 => routes.values().next().cloned(),
            Some(rest) => rest
                .strip_prefix('/')
                .and_then(|key| routes.get(key.trim_end_matches('/')).cloned()),
            None => None,
        }
    };
    let Some(route) = route else {
        return Response::text(
            404,
            "no WEEP workspace at this path: use the WEEP_MCP_URL a WEEP terminal has",
        );
    };
    match request.method.as_str() {
        "POST" => {}
        // No stream of the server's own (it sends nothing unasked) and no
        // session to end.
        "GET" | "DELETE" => return Response::empty(405).with("Allow", "POST"),
        _ => return Response::empty(405).with("Allow", "POST"),
    }
    let cx = Context {
        host: route.host.as_ref(),
        permissions: shared.permissions.read().map(|p| *p).unwrap_or_default(),
        ask_timeout: shared.ask_timeout.read().map(|t| *t).unwrap_or(ASK_TIMEOUT),
        results: &route.results,
    };
    match rpc::handle_body(&cx, &request.body) {
        Some(answer) => {
            let status = if answer["error"]["code"] == rpc::PARSE_ERROR {
                400
            } else {
                200
            };
            Response::json(status, answer.to_string())
        }
        None => Response::empty(202),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_names_only() {
        assert!(loopback_host("127.0.0.1:4000"));
        assert!(loopback_host("localhost"));
        assert!(loopback_host("[::1]:80"));
        assert!(!loopback_host("evil.example:4000"));
        assert!(!loopback_host("127.0.0.1.evil.example"));
        assert!(loopback_origin("http://localhost:3000"));
        assert!(!loopback_origin("https://evil.example"));
        assert!(!loopback_origin("null"));
    }

    #[test]
    fn tokens_compare_whole() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"ab"));
        let a = random_hex(32).unwrap();
        assert_eq!(a.len(), 64);
        assert_ne!(a, random_hex(32).unwrap());
    }
}
