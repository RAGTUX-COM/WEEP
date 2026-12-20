//! The little of HTTP/1.1 that MCP's Streamable HTTP needs from a client on
//! the same machine: a request line, headers, a body of `Content-Length`
//! bytes, and a response with a length. No chunked request body, no TLS (the
//! server listens on loopback only), keep-alive by default.

use std::io::{self, BufRead, BufReader, Read, Write};

/// The most a request's line and headers may take.
const HEAD_LIMIT: usize = 64 * 1024;
/// The most a request's body may take (a SQL text, a connection's row).
pub const BODY_LIMIT: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub path: String,
    /// Names in lower case, in the order sent.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// `HTTP/1.0` or `Connection: close`: the connection ends after the
    /// response.
    pub close: bool,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Why no request could be read.
#[derive(Debug)]
pub enum ReadError {
    /// The client closed the connection between requests.
    Closed,
    /// Not a request this server takes; answered with this status, then the
    /// connection ends.
    Bad(u16, &'static str),
    Io(io::Error),
}

impl From<io::Error> for ReadError {
    fn from(e: io::Error) -> ReadError {
        ReadError::Io(e)
    }
}

/// Reads one request.
pub fn read_request<R: Read>(reader: &mut BufReader<R>) -> Result<Request, ReadError> {
    let mut head = 0usize;
    let mut line = String::new();
    // Blank lines before a request are allowed (RFC 9112, 2.2).
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Err(ReadError::Closed);
        }
        head += n;
        if head > HEAD_LIMIT {
            return Err(ReadError::Bad(431, "request head too large"));
        }
        if !line.trim().is_empty() {
            break;
        }
    }
    let mut parts = line.split_whitespace();
    let (Some(method), Some(path), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(ReadError::Bad(400, "bad request line"));
    };
    if !version.starts_with("HTTP/1.") {
        return Err(ReadError::Bad(505, "HTTP/1.1 only"));
    }
    let mut request = Request {
        method: method.to_string(),
        path: path.to_string(),
        close: version == "HTTP/1.0",
        ..Request::default()
    };
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Err(ReadError::Bad(400, "the request ended in its headers"));
        }
        head += n;
        if head > HEAD_LIMIT {
            return Err(ReadError::Bad(431, "request head too large"));
        }
        let text = line.trim_end_matches(['\r', '\n']);
        if text.is_empty() {
            break;
        }
        let Some((name, value)) = text.split_once(':') else {
            return Err(ReadError::Bad(400, "bad header"));
        };
        request
            .headers
            .push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
    }
    if let Some(connection) = request.header("connection") {
        if connection.eq_ignore_ascii_case("close") {
            request.close = true;
        } else if connection.eq_ignore_ascii_case("keep-alive") {
            request.close = false;
        }
    }
    if request
        .header("transfer-encoding")
        .is_some_and(|v| !v.eq_ignore_ascii_case("identity"))
    {
        return Err(ReadError::Bad(411, "send a Content-Length"));
    }
    let length = match request.header("content-length") {
        Some(text) => text
            .parse::<usize>()
            .map_err(|_| ReadError::Bad(400, "bad Content-Length"))?,
        None => 0,
    };
    if length > BODY_LIMIT {
        return Err(ReadError::Bad(413, "request body too large"));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    request.body = body;
    Ok(request)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn json(status: u16, body: String) -> Response {
        Response {
            status,
            headers: vec![("Content-Type", "application/json".to_string())],
            body: body.into_bytes(),
        }
    }

    pub fn text(status: u16, body: &str) -> Response {
        Response {
            status,
            headers: vec![("Content-Type", "text/plain; charset=utf-8".to_string())],
            body: body.as_bytes().to_vec(),
        }
    }

    pub fn empty(status: u16) -> Response {
        Response {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Response {
        self.headers.push((name, value.into()));
        self
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        411 => "Length Required",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        431 => "Request Header Fields Too Large",
        505 => "HTTP Version Not Supported",
        _ => "Error",
    }
}

/// Writes a response; `close` says the connection ends after it.
pub fn write_response<W: Write>(out: &mut W, response: &Response, close: bool) -> io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\n",
        response.status,
        reason(response.status)
    );
    for (name, value) in &response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(&format!("Content-Length: {}\r\n", response.body.len()));
    head.push_str("Cache-Control: no-store\r\n");
    if close {
        head.push_str("Connection: close\r\n");
    }
    head.push_str("\r\n");
    out.write_all(head.as_bytes())?;
    out.write_all(&response.body)?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Request, ReadError> {
        read_request(&mut BufReader::new(text.as_bytes()))
    }

    #[test]
    fn a_post_with_a_body() {
        let r = read(
            "POST /mcp/abc HTTP/1.1\r\nHost: 127.0.0.1:5\r\nContent-Length: 2\r\nAuthorization: Bearer x\r\n\r\n{}",
        )
        .unwrap();
        assert_eq!(r.method, "POST");
        assert_eq!(r.path, "/mcp/abc");
        assert_eq!(r.header("AUTHORIZATION"), Some("Bearer x"));
        assert_eq!(r.body, b"{}");
        assert!(!r.close);
    }

    #[test]
    fn two_requests_on_one_connection() {
        let text = "GET / HTTP/1.1\r\n\r\nPOST /x HTTP/1.0\r\nContent-Length: 1\r\n\r\nz";
        let mut reader = BufReader::new(text.as_bytes());
        assert_eq!(read_request(&mut reader).unwrap().method, "GET");
        let second = read_request(&mut reader).unwrap();
        assert_eq!(second.body, b"z");
        assert!(second.close);
        assert!(matches!(read_request(&mut reader), Err(ReadError::Closed)));
    }

    #[test]
    fn what_is_refused() {
        assert!(matches!(
            read("POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n"),
            Err(ReadError::Bad(411, _))
        ));
        assert!(matches!(
            read("POST / HTTP/1.1\r\nContent-Length: 999999999\r\n\r\n"),
            Err(ReadError::Bad(413, _))
        ));
        assert!(matches!(
            read("nonsense\r\n\r\n"),
            Err(ReadError::Bad(400, _))
        ));
        assert!(matches!(
            read("GET / HTTP/2\r\n\r\n"),
            Err(ReadError::Bad(505, _))
        ));
    }

    #[test]
    fn a_response_has_its_length() {
        let mut out = Vec::new();
        write_response(&mut out, &Response::json(200, "{}".into()), false).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("Content-Length: 2\r\n"));
        assert!(text.ends_with("\r\n\r\n{}"));
    }
}
