//! A request as it goes out: the variables put in, the address made
//! whole, the body read.
//!
//! A `{{name}}` is looked for in the chosen environment, then among the
//! file's in-place variables, a `{{$name}}` among the dynamic ones. A name
//! nothing gives refuses the request (it is not sent with the braces in
//! it), and so does a body file outside the workspace, the private
//! environment file as a body, and a protocol WEEP does not speak.
//!
//! Every value the private environment file gave is remembered
//! ([`Resolved::mask`]): whatever is shown or said of the request goes
//! through it first.

use crate::env::{self, Variables};
use crate::parse::{BodyPart, HttpFile, Request};
use base64::Engine as _;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What the user's own settings allow beyond the default. A workspace's
/// file never sets these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// A `< file` body from outside the workspace.
    pub outside_files: bool,
    /// `{{$env.NAME}}`: this machine's environment variables.
    pub system_environment: bool,
}

/// Where a request comes from.
#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    pub file: &'a HttpFile,
    /// The request file's path: a body file is relative to its folder.
    pub path: &'a Path,
    /// The workspace's root.
    pub root: &'a Path,
    pub environment: Option<&'a Variables>,
    pub options: Options,
}

/// The largest body file read.
pub const MAX_BODY_FILE: u64 = 64 * 1024 * 1024;

/// The largest body put together of a request's parts.
pub const MAX_BODY: u64 = 256 * 1024 * 1024;

/// The most text all of a request's variables may give together, each use
/// counted: in-place variables that name one another several times grow
/// with every level.
pub const MAX_FILLED: usize = 16 * 1024 * 1024;

/// How deep in-place variables may name one another.
const MAX_DEPTH: usize = 8;

/// The dynamic variables WEEP gives a value, as written after `{{`.
/// `$env.NAME` is one more, behind the user's key.
pub const DYNAMIC: &[&str] = &[
    "$uuid",
    "$timestamp",
    "$isoTimestamp",
    "$randomInt",
    "$random.uuid",
    "$random.integer",
    "$random.float",
    "$random.alphabetic",
    "$random.alphanumeric",
    "$random.hexadecimal",
    "$random.email",
    "$projectRoot",
];

/// Whether `name` (with its `$`) is a dynamic variable WEEP knows.
pub fn is_dynamic(name: &str) -> bool {
    let word = name.split('(').next().unwrap_or(name).trim();
    DYNAMIC.contains(&word)
        || word
            .strip_prefix("$env.")
            .is_some_and(|rest| !rest.is_empty())
}

/// Why a request is not sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Names no environment, in-place or dynamic variable gives.
    Unresolved(Vec<String>),
    /// `{{$env.NAME}}` without the user's setting.
    SystemEnvironment(String),
    NoTarget,
    /// A target that is a path alone, with no `Host` header.
    NoHost,
    /// A scheme other than `http` and `https`, or a method that is
    /// another protocol's word.
    Protocol(String),
    BodyFileOutside(PathBuf),
    BodyFilePrivate,
    BodyFile(PathBuf, String),
    /// The body's parts together go past [`MAX_BODY`].
    BodyTooLarge,
    /// The variables together go past [`MAX_FILLED`].
    FilledTooLarge,
    /// An in-place variable that names itself, or others too deep.
    Nested(String),
}

impl Refusal {
    /// The same with what the private file gave masked: a body file's
    /// path and a scheme may hold a variable's value.
    fn masked(self, secrets: &[String]) -> Refusal {
        let path = |path: PathBuf| PathBuf::from(mask(&path.display().to_string(), secrets));
        match self {
            Refusal::Protocol(what) => Refusal::Protocol(mask(&what, secrets)),
            Refusal::BodyFileOutside(file) => Refusal::BodyFileOutside(path(file)),
            Refusal::BodyFile(file, why) => Refusal::BodyFile(path(file), mask(&why, secrets)),
            other => other,
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::Unresolved(names) => {
                let list: Vec<String> = names.iter().map(|n| format!("{{{{{n}}}}}")).collect();
                write!(
                    f,
                    "Not sent: no value for {}. Choose an environment that has it, or define it in the file (@name = value).",
                    list.join(", ")
                )
            }
            Refusal::SystemEnvironment(name) => write!(
                f,
                "Not sent: {{{{$env.{name}}}}} reads this machine's environment, which is off. Turn on weep.http.systemEnvironment in your own settings to allow it."
            ),
            Refusal::NoTarget => f.write_str("Not sent: the request has no address."),
            Refusal::NoHost => {
                f.write_str("Not sent: the address is a path alone and no Host header names the server.")
            }
            Refusal::Protocol(what) => {
                write!(f, "Not sent: WEEP sends http and https requests only, not {what}.")
            }
            Refusal::BodyFileOutside(path) => write!(
                f,
                "Not sent: the body file {} is outside the workspace. Turn on weep.http.filesOutsideWorkspace in your own settings to allow it.",
                path.display()
            ),
            Refusal::BodyFilePrivate => f.write_str(
                "Not sent: the private environment file is never a request's body.",
            ),
            Refusal::BodyFile(path, why) => {
                write!(f, "Not sent: the body file {} could not be read: {why}", path.display())
            }
            Refusal::BodyTooLarge => write!(
                f,
                "Not sent: the body is larger than {} MiB.",
                MAX_BODY / (1024 * 1024)
            ),
            Refusal::FilledTooLarge => write!(
                f,
                "Not sent: the request's variables together give more than {} MiB of text.",
                MAX_FILLED / (1024 * 1024)
            ),
            Refusal::Nested(name) => write!(
                f,
                "Not sent: the file's variable {{{{{name}}}}} names itself, or variables that name others more than {MAX_DEPTH} deep."
            ),
        }
    }
}

/// A request ready to send.
#[derive(Clone, PartialEq, Eq)]
pub struct Resolved {
    pub method: String,
    pub url: String,
    /// The version as written, if any. WEEP speaks HTTP/1.1.
    pub version: Option<String>,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub no_redirect: bool,
    pub timeout: Option<Duration>,
    pub connection_timeout: Option<Duration>,
    /// What the run says beside the response, in WEEP's words.
    pub notes: Vec<String>,
    /// Which of `headers` hold a value the private file gave.
    private_headers: Vec<bool>,
    /// What the private file gave, as [`mask`] looks for it.
    secrets: Vec<String>,
}

impl std::fmt::Debug for Resolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the headers or the body, which may hold what the private
        // file gave.
        write!(f, "Resolved({} {})", self.method, self.mask(&self.url))
    }
}

/// What stands for a masked value.
pub const MASK: &str = "***";

impl Resolved {
    /// `text` with every value the private environment file gave to this
    /// request replaced by [`MASK`]: as it is, percent-encoded in any
    /// way (`%2f`, `+` for a blank, encoded again inside another
    /// address), in Base64, and in letters of the other case, as an
    /// address' host may come back.
    pub fn mask(&self, text: &str) -> String {
        mask(text, &self.secrets)
    }

    /// Whether header `ix` holds a value the private file gave.
    pub(crate) fn private_header(&self, ix: usize) -> bool {
        self.private_headers.get(ix).copied().unwrap_or(true)
    }

    /// Whether the private file gave any of the request's values.
    pub fn has_secrets(&self) -> bool {
        !self.secrets.is_empty()
    }
}

/// `bytes` with each `%XX` as the byte it stands for, every byte with the
/// part of the source it comes from; `None` where there is none.
fn decoded(bytes: &[(u8, usize, usize)]) -> Option<Vec<(u8, usize, usize)>> {
    let hex = |b: u8| (b as char).to_digit(16);
    let mut out = Vec::with_capacity(bytes.len());
    let mut any = false;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].0 == b'%' && i + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex(bytes[i + 1].0), hex(bytes[i + 2].0)) {
                out.push(((high * 16 + low) as u8, bytes[i].1, bytes[i + 2].2));
                any = true;
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    any.then_some(out)
}

/// See [`Resolved::mask`].
fn mask(text: &str, secrets: &[String]) -> String {
    if secrets.is_empty() {
        return text.to_string();
    }
    let mut bytes: Vec<(u8, usize, usize)> = text
        .bytes()
        .enumerate()
        .map(|(i, b)| (b, i, i + 1))
        .collect();
    let mut found: Vec<(usize, usize)> = Vec::new();
    // The text as it is, then decoded: an address inside another's query
    // is encoded twice, one more level for good measure.
    for _ in 0..4 {
        for secret in secrets.iter().map(|s| s.as_bytes()) {
            let mut at = 0;
            while at + secret.len() <= bytes.len() {
                let same = secret
                    .iter()
                    .zip(&bytes[at..])
                    .all(|(s, (b, _, _))| s.eq_ignore_ascii_case(b) || (*s == b' ' && *b == b'+'));
                if same {
                    found.push((bytes[at].1, bytes[at + secret.len() - 1].2));
                    at += secret.len();
                } else {
                    at += 1;
                }
            }
        }
        match decoded(&bytes) {
            Some(next) => bytes = next,
            None => break,
        }
    }
    found.sort_unstable();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (start, end) in found {
        if start >= at {
            out.push_str(&text[at..start]);
            out.push_str(MASK);
        }
        at = at.max(end);
    }
    out.push_str(&text[at..]);
    out
}

struct Filler<'a> {
    source: &'a Source<'a>,
    /// The file's in-place variables, the last of a name.
    in_place: HashMap<&'a str, &'a str>,
    /// What the variables gave so far, against [`MAX_FILLED`].
    spent: usize,
    /// Whether the private file gave something since this was last off.
    private: bool,
    unresolved: Vec<String>,
    refused: Option<Refusal>,
    secrets: Vec<String>,
    random: Random,
}

impl Filler<'_> {
    /// `text` with its `{{names}}` replaced.
    fn fill(&mut self, text: &str, depth: usize) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(open) = rest.find("{{") {
            let Some(close) = rest[open + 2..].find("}}") else {
                break;
            };
            out.push_str(&rest[..open]);
            let name = rest[open + 2..open + 2 + close].trim();
            if self.spent > MAX_FILLED {
                self.refused.get_or_insert(Refusal::FilledTooLarge);
                return out;
            }
            match self.value(name, depth) {
                Some(value) => {
                    // Some more for the use: a name for nothing costs too.
                    self.spent += value.len() + 8;
                    out.push_str(&value);
                }
                None => {
                    if !self.unresolved.iter().any(|n| n == name) {
                        self.unresolved.push(name.to_string());
                    }
                }
            }
            rest = &rest[open + 2 + close + 2..];
        }
        out.push_str(rest);
        out
    }

    fn value(&mut self, name: &str, depth: usize) -> Option<String> {
        if let Some(dynamic) = name.strip_prefix('$') {
            return self.dynamic(dynamic);
        }
        if let Some(found) = self.source.environment.and_then(|e| e.get(name)) {
            let text = env::text_of(&found.json);
            if found.secret && !text.is_empty() {
                self.secret(&text);
            }
            return Some(text);
        }
        let written = *self.in_place.get(name)?;
        // An in-place variable's value may name others.
        if depth >= MAX_DEPTH && written.contains("{{") {
            self.refused
                .get_or_insert_with(|| Refusal::Nested(name.to_string()));
            return Some(String::new());
        }
        Some(self.fill(written, depth + 1))
    }

    /// Remembers a value of the private file (or of this machine's
    /// environment) in the forms a request or an answer to it may carry;
    /// [`mask`] itself undoes percent-encoding.
    fn secret(&mut self, text: &str) {
        self.private = true;
        if self.secrets.iter().any(|s| s == text) {
            return;
        }
        use base64::engine::general_purpose as b64;
        let plain: Vec<(u8, usize, usize)> = text.bytes().map(|b| (b, 0, 0)).collect();
        let undone = decoded(&plain)
            .and_then(|bytes| String::from_utf8(bytes.iter().map(|b| b.0).collect()).ok());
        for form in [
            text.to_string(),
            text.trim().to_string(),
            // An address ends at a `#`.
            text.split('#').next().unwrap_or("").trim().to_string(),
            undone.unwrap_or_default(),
            b64::STANDARD.encode(text),
            b64::STANDARD_NO_PAD.encode(text),
            b64::URL_SAFE_NO_PAD.encode(text),
        ] {
            if !form.is_empty() && !self.secrets.contains(&form) {
                self.secrets.push(form);
            }
        }
    }

    fn dynamic(&mut self, name: &str) -> Option<String> {
        let (word, args) = match name.split_once('(') {
            Some((word, rest)) => (
                word.trim(),
                rest.trim_end_matches(')')
                    .split(',')
                    .map(|a| a.trim().to_string())
                    .filter(|a| !a.is_empty())
                    .collect::<Vec<_>>(),
            ),
            None => (name, Vec::new()),
        };
        let number = |ix: usize, default: f64| -> f64 {
            args.get(ix).and_then(|a| a.parse().ok()).unwrap_or(default)
        };
        let length = args
            .first()
            .and_then(|a| a.parse::<usize>().ok())
            .filter(|n| *n > 0)
            .map(|n| n.min(4096));
        const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
        const ALNUM: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_";
        const HEX: &[u8] = b"0123456789abcdef";
        match word {
            "uuid" | "random.uuid" => Some(self.random.uuid()),
            "timestamp" => Some(unix_now().to_string()),
            "isoTimestamp" => Some(iso(unix_now())),
            "randomInt" => Some(self.random.below(1000).to_string()),
            "random.integer" => {
                let (from, to) = (number(0, 0.0) as i64, number(1, 1000.0) as i64);
                let span = to.saturating_sub(from).max(1) as u64;
                Some((from + self.random.below(span) as i64).to_string())
            }
            "random.float" => {
                let (from, to) = (number(0, 0.0), number(1, 1000.0));
                let unit = self.random.below(1 << 53) as f64 / (1u64 << 53) as f64;
                Some((from + unit * (to - from)).to_string())
            }
            "random.alphabetic" => Some(self.random.from(LETTERS, length?)),
            "random.alphanumeric" => Some(self.random.from(ALNUM, length?)),
            "random.hexadecimal" => Some(self.random.from(HEX, length?)),
            "random.email" => Some(format!(
                "{}@{}.example",
                self.random.from(&LETTERS[..26], 8),
                self.random.from(&LETTERS[..26], 6)
            )),
            "projectRoot" => Some(self.source.root.display().to_string()),
            _ => {
                let variable = word.strip_prefix("env.")?;
                if !self.source.options.system_environment {
                    self.refused
                        .get_or_insert(Refusal::SystemEnvironment(variable.to_string()));
                    return Some(String::new());
                }
                let value = std::env::var(variable).ok()?;
                // This machine's environment holds tokens too.
                if !value.is_empty() {
                    self.secret(&value);
                }
                Some(value)
            }
        }
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Seconds since the epoch as `2026-12-24T10:00:00Z`.
pub(crate) fn iso(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Days to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Random test data, not secrets: seeded from the process's hash seed and
/// the clock.
struct Random(u64);

impl Random {
    fn new() -> Random {
        use std::hash::{BuildHasher, Hasher};
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        Random(hasher.finish() | 1)
    }

    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    fn from(&mut self, set: &[u8], len: usize) -> String {
        (0..len)
            .map(|_| set[self.below(set.len() as u64) as usize] as char)
            .collect()
    }

    fn uuid(&mut self) -> String {
        let (a, b) = (self.next(), self.next());
        format!(
            "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
            a >> 32,
            (a >> 16) & 0xffff,
            a & 0xfff,
            ((b >> 48) & 0x3fff) | 0x8000,
            b & 0xffff_ffff_ffff
        )
    }
}

/// An address with what a URL cannot carry percent-encoded: blanks,
/// controls, quotes, brackets and whatever is not ASCII. What is already
/// an escape or has a meaning in a URL stays.
pub fn encode_url(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let keep = c.is_ascii_alphanumeric() || "-._~:/?#[]@!$&'()*+,;=%".contains(c);
        if keep {
            out.push(c);
        } else {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

/// An `Authorization` value of a scheme, a user and a password, the password
/// to the value's end. A blank inside a `{{variable}}`'s braces parts nothing.
fn credentials(value: &str) -> Option<(&str, &str, &str)> {
    fn word(text: &str) -> Option<(&str, &str)> {
        let mut open = false;
        for (at, c) in text.char_indices() {
            if text[at..].starts_with("{{") {
                open = true;
            } else if text[at..].starts_with("}}") {
                open = false;
            } else if !open && c.is_whitespace() {
                return Some((&text[..at], text[at..].trim()));
            }
        }
        None
    }
    let (scheme, rest) = word(value.trim())?;
    let (user, password) = word(rest)?;
    Some((scheme, user, password))
}

/// The body file a request names, checked: inside the workspace unless
/// the user's settings allow more, and never the private environment file.
/// Its real path and size.
fn body_file(written: &str, source: &Source<'_>) -> Result<(PathBuf, u64), Refusal> {
    let folder = source.path.parent().unwrap_or(Path::new("."));
    let path = folder.join(written);
    if env::is_private(&path) {
        return Err(Refusal::BodyFilePrivate);
    }
    let real = path
        .canonicalize()
        .map_err(|e| Refusal::BodyFile(path.clone(), e.to_string()))?;
    // By its real name, or as what the name of a private file leads to.
    if env::is_private(&real) || env::is_really_private(&real, source.path, source.root) {
        return Err(Refusal::BodyFilePrivate);
    }
    if !source.options.outside_files {
        let root = source
            .root
            .canonicalize()
            .unwrap_or(source.root.to_path_buf());
        if !real.starts_with(&root) {
            return Err(Refusal::BodyFileOutside(path));
        }
    }
    let meta =
        std::fs::metadata(&real).map_err(|e| Refusal::BodyFile(path.clone(), e.to_string()))?;
    if !meta.is_file() {
        return Err(Refusal::BodyFile(path, "not a file".into()));
    }
    if meta.len() > MAX_BODY_FILE {
        return Err(Refusal::BodyFile(path, "larger than 64 MiB".into()));
    }
    Ok((real, meta.len()))
}

/// Puts a request together. Reads the body's files; sends nothing.
/// A refusal's words hold nothing the private file gave.
pub fn resolve(request: &Request, source: &Source<'_>) -> Result<Resolved, Refusal> {
    let mut filler = Filler {
        source,
        in_place: source
            .file
            .variables
            .iter()
            .map(|v| (v.name.text.as_str(), v.value.text.as_str()))
            .collect(),
        spent: 0,
        private: false,
        unresolved: Vec::new(),
        refused: None,
        secrets: Vec::new(),
        random: Random::new(),
    };
    let resolved = put_together(request, source, &mut filler);
    resolved.map_err(|refusal| refusal.masked(&filler.secrets))
}

fn put_together(
    request: &Request,
    source: &Source<'_>,
    filler: &mut Filler<'_>,
) -> Result<Resolved, Refusal> {
    let mut notes = Vec::new();

    let method = request.method_name().to_string();
    if matches!(method.as_str(), "GRAPHQL" | "WEBSOCKET" | "GRPC") {
        return Err(Refusal::Protocol(format!("a {method} request")));
    }

    let target = filler.fill(&request.target.text, 0);
    let target = target.trim();
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut private_headers = Vec::new();
    for header in &request.headers {
        filler.private = false;
        let written = header.value.text.as_str();
        let mut value = filler.fill(written, 0);
        if header.name.text.eq_ignore_ascii_case("authorization") {
            // `Basic user password` is the two as the header wants them.
            // Told apart as written: a blank in a variable's value is the
            // user's or the password's own. Else both may be one variable's.
            let (scheme, pair) = match credentials(written) {
                Some((scheme, user, password)) => (
                    scheme.to_string(),
                    Some((filler.fill(user, 0), filler.fill(password, 0))),
                ),
                None => match credentials(&value) {
                    Some((scheme, user, password)) => {
                        let pair = (user.to_string(), password.to_string());
                        (scheme.to_string(), Some(pair))
                    }
                    None => (String::new(), None),
                },
            };
            if let ("Basic" | "basic", Some((user, password))) = (scheme.as_str(), &pair) {
                let pair = format!("{user}:{password}");
                let encoded = base64::engine::general_purpose::STANDARD.encode(&pair);
                // The header says whether the private file gave any of it.
                if filler.private {
                    filler.secret(&pair);
                }
                value = format!("Basic {encoded}");
            } else if matches!((scheme.as_str(), &pair), ("Digest" | "digest", Some((user, _))) if !user.contains('='))
            {
                notes.push(
                    "Digest authentication is not worked out: the header is sent as written".into(),
                );
            }
        }
        headers.push((header.name.text.clone(), value));
        private_headers.push(filler.private);
    }

    let mut body = Vec::new();
    let joint: &[u8] = if request.multipart { b"\r\n" } else { b"\n" };
    for (ix, part) in request.body.iter().enumerate() {
        match part {
            BodyPart::Text(text) => {
                if ix > 0 {
                    body.extend_from_slice(joint);
                }
                body.extend_from_slice(filler.fill(&text.text, 0).as_bytes());
            }
            BodyPart::File { path, substitute } => {
                let written = filler.fill(&path.text, 0);
                // Refused below: no file is read for it.
                if filler.refused.is_some() || !filler.unresolved.is_empty() {
                    continue;
                }
                let (real, len) = body_file(&written, source)?;
                if body.len() as u64 + len > MAX_BODY {
                    return Err(Refusal::BodyTooLarge);
                }
                let bytes = std::fs::read(&real)
                    .map_err(|e| Refusal::BodyFile(real.clone(), e.to_string()))?;
                if ix > 0 {
                    body.extend_from_slice(joint);
                }
                if *substitute {
                    let text = String::from_utf8_lossy(&bytes);
                    body.extend_from_slice(filler.fill(&text, 0).as_bytes());
                } else {
                    body.extend_from_slice(&bytes);
                }
            }
        }
    }

    if let Some(refused) = filler.refused.take() {
        return Err(refused);
    }
    if !filler.unresolved.is_empty() {
        return Err(Refusal::Unresolved(std::mem::take(&mut filler.unresolved)));
    }
    if target.is_empty() {
        return Err(Refusal::NoTarget);
    }

    // The address made whole.
    let mut url = if target.starts_with('/') || target == "*" {
        let host = headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("host"))
            .map(|(_, v)| v.trim().to_string())
            .filter(|h| !h.is_empty())
            .ok_or(Refusal::NoHost)?;
        format!("http://{host}{}", if target == "*" { "/" } else { target })
    } else if let Some((scheme, _)) = target.split_once("://") {
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return Err(Refusal::Protocol(format!("{scheme}://")));
        }
        target.to_string()
    } else {
        format!("http://{target}")
    };
    // A fragment stays with the client.
    if let Some(hash) = url.find('#') {
        url.truncate(hash);
    }
    if !request.tags.no_auto_encoding {
        url = encode_url(&url);
    }

    if let Some(version) = &request.version {
        if version.text != "HTTP/1.1" {
            notes.push(format!("Sent as HTTP/1.1, not {}", version.text));
        }
    }
    let mut said = HashSet::new();
    for skipped in &request.skipped {
        if said.insert((skipped.row, skipped.kind.reason())) {
            notes.push(format!(
                "Line {}: {}",
                skipped.row + 1,
                skipped.kind.reason()
            ));
        }
    }

    Ok(Resolved {
        method,
        url,
        version: request.version.as_ref().map(|v| v.text.clone()),
        headers,
        body,
        no_redirect: request.tags.no_redirect,
        timeout: request.tags.timeout,
        connection_timeout: request.tags.connection_timeout,
        notes,
        private_headers,
        secrets: filler.secrets.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;
    use serde_json::json;

    fn source<'a>(
        file: &'a HttpFile,
        path: &'a Path,
        root: &'a Path,
        environment: Option<&'a Variables>,
    ) -> Source<'a> {
        Source {
            file,
            path,
            root,
            environment,
            options: Options::default(),
        }
    }

    #[test]
    fn variables_come_from_the_environment_then_the_file() {
        let file = parse(
            "@host = file.test\n@base = http://{{host}}/v1\n@only = here\nPOST {{base}}/a b?q={{only}}#frag\nX-Key: {{key}}\nAuthorization: Basic {{user}} {{key}}\n\n{\"n\": {{n}}, \"id\": \"{{$uuid}}\"}\n",
        );
        let mut env = Variables::default();
        env.insert("host", json!("env.test"), false);
        env.insert("user", json!("ann"), false);
        env.insert("key", json!("s3cret/+"), true);
        env.insert("n", json!(7), false);
        let root = Path::new("/w");
        let path = root.join("a.http");
        let r = resolve(&file.requests[0], &source(&file, &path, root, Some(&env))).unwrap();
        assert_eq!(r.method, "POST");
        // The environment's value goes over the file's; a blank is
        // encoded, the fragment dropped.
        assert_eq!(r.url, "http://env.test/v1/a%20b?q=here");
        assert_eq!(r.headers[0], ("X-Key".to_string(), "s3cret/+".to_string()));
        let basic = base64::engine::general_purpose::STANDARD.encode("ann:s3cret/+");
        assert_eq!(r.headers[1].1, format!("Basic {basic}"));
        let body = String::from_utf8(r.body.clone()).unwrap();
        assert!(body.starts_with("{\"n\": 7, \"id\": \""), "{body}");
        let uuid = &body[16..52];
        assert_eq!(uuid.len(), 36);
        assert_eq!(uuid.as_bytes()[14], b'4');
        // What the private file gave is masked in every form.
        assert!(r.has_secrets());
        assert_eq!(r.mask("key s3cret/+ here"), "key *** here");
        assert_eq!(r.mask(&r.headers[1].1), "Basic ***");
        assert_eq!(r.mask("?k=s3cret%2F%2B"), "?k=***");
        assert!(!format!("{r:?}").contains("s3cret"));
    }

    #[test]
    fn a_name_nothing_gives_refuses_the_request() {
        let file = parse("GET http://{{host}}/{{a}}/{{ a }}\nX: {{$nothing}}\n");
        let root = Path::new("/w");
        let path = root.join("a.http");
        let refused = resolve(&file.requests[0], &source(&file, &path, root, None)).unwrap_err();
        assert_eq!(
            refused,
            Refusal::Unresolved(vec!["host".into(), "a".into(), "$nothing".into()])
        );
        assert!(refused
            .to_string()
            .contains("{{host}}, {{a}}, {{$nothing}}"));
    }

    #[test]
    fn the_address_is_made_whole() {
        let root = Path::new("/w");
        let path = root.join("a.http");
        let url = |text: &str| {
            let file = parse(text);
            resolve(&file.requests[0], &source(&file, &path, root, None)).map(|r| r.url)
        };
        assert_eq!(url("example.test/a").unwrap(), "http://example.test/a");
        assert_eq!(
            url("GET /a?b=c\nHost: h.test:8080").unwrap(),
            "http://h.test:8080/a?b=c"
        );
        assert_eq!(url("GET /a").unwrap_err(), Refusal::NoHost);
        assert_eq!(
            url("GET https://h.test/ä").unwrap(),
            "https://h.test/%C3%A4"
        );
        assert_eq!(
            url("# @no-auto-encoding\nGET https://h.test/a b").unwrap(),
            "https://h.test/a b"
        );
        assert_eq!(
            url("GET https://h.test/a%20b").unwrap(),
            "https://h.test/a%20b"
        );
        assert!(matches!(url("GET ws://h.test/"), Err(Refusal::Protocol(_))));
        assert!(matches!(
            url("WEBSOCKET wss://h.test/"),
            Err(Refusal::Protocol(_))
        ));
        assert!(matches!(
            url("GET file:///etc/passwd"),
            Err(Refusal::Protocol(_))
        ));
    }

    #[test]
    fn a_body_file_stays_inside_the_workspace() {
        let outer = tempfile::tempdir().unwrap();
        let root = outer.path().join("w");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("in.json"), b"{\"a\": \"{{x}}\"}").unwrap();
        std::fs::write(outer.path().join("outside.txt"), b"mine").unwrap();
        std::fs::write(root.join(env::PRIVATE), b"{}").unwrap();
        let path = root.join("sub/a.http");
        let run = |text: &str, options: Options| {
            let file = parse(text);
            let mut s = source(&file, &path, &root, None);
            s.options = options;
            resolve(&file.requests[0], &s).map(|r| String::from_utf8(r.body).unwrap())
        };
        let off = Options::default();
        // As it is, and with the variables put in.
        assert_eq!(
            run("@x = 1\nPOST http://h\n\n< ../in.json\n", off).unwrap(),
            "{\"a\": \"{{x}}\"}"
        );
        assert_eq!(
            run("@x = 1\nPOST http://h\n\n<@ ../in.json\n", off).unwrap(),
            "{\"a\": \"1\"}"
        );
        assert_eq!(
            run("POST http://h\n\nbefore\n< ../in.json\nafter\n", off).unwrap(),
            "before\n{\"a\": \"{{x}}\"}\nafter"
        );
        assert!(matches!(
            run("POST http://h\n\n< ../../outside.txt\n", off),
            Err(Refusal::BodyFileOutside(_))
        ));
        let outside = Options {
            outside_files: true,
            ..off
        };
        assert_eq!(
            run("POST http://h\n\n< ../../outside.txt\n", outside).unwrap(),
            "mine"
        );
        assert!(matches!(
            run(
                "POST http://h\n\n< ../http-client.private.env.json\n",
                outside
            ),
            Err(Refusal::BodyFilePrivate)
        ));
        assert!(matches!(
            run("POST http://h\n\n< ./nothing.txt\n", off),
            Err(Refusal::BodyFile(..))
        ));
        #[cfg(unix)]
        {
            // A link out of the workspace is outside it.
            std::os::unix::fs::symlink(outer.path().join("outside.txt"), root.join("link.txt"))
                .unwrap();
            assert!(matches!(
                run("POST http://h\n\n< ../link.txt\n", off),
                Err(Refusal::BodyFileOutside(_))
            ));
        }
    }

    #[test]
    fn this_machines_environment_only_with_the_users_setting() {
        let file = parse("GET http://h/{{$env.PATH}}\n");
        let root = Path::new("/w");
        let path = root.join("a.http");
        let mut s = source(&file, &path, root, None);
        assert_eq!(
            resolve(&file.requests[0], &s).unwrap_err(),
            Refusal::SystemEnvironment("PATH".into())
        );
        s.options.system_environment = true;
        let r = resolve(&file.requests[0], &s).unwrap();
        assert!(r.url.len() > "http://h/".len());
        assert!(r.has_secrets());
    }

    #[test]
    fn dynamic_values_and_notes() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(1_798_106_096), "2026-12-24T09:54:56Z");
        assert_eq!(iso(951_782_400), "2000-02-29T00:00:00Z");
        let file = parse(
            "GET http://h/{{$random.integer(5, 6)}}/{{$random.hexadecimal(4)}}/{{$timestamp}}/{{$randomInt}}/{{$random.alphabetic(3)}} HTTP/2\n\n> {% x %}\n",
        );
        let root = Path::new("/w");
        let path = root.join("a.http");
        let r = resolve(&file.requests[0], &source(&file, &path, root, None)).unwrap();
        let parts: Vec<&str> = r.url.trim_start_matches("http://h/").split('/').collect();
        assert_eq!(parts[0], "5");
        assert_eq!(parts[1].len(), 4);
        assert!(parts[2].parse::<u64>().unwrap() > 1_700_000_000);
        assert!(parts[3].parse::<u64>().unwrap() < 1000);
        assert!(parts[4].chars().all(|c| c.is_ascii_alphabetic()));
        assert_eq!(r.notes.len(), 2);
        assert!(r.notes[0].contains("HTTP/1.1"));
        assert!(r.notes[1].starts_with("Line 3: a response handler script is not run"));
    }

    #[test]
    fn a_private_value_is_masked_in_every_form_an_address_gives_it() {
        let file = parse("GET http://u:{{pw}}@h/?t={{pw}}\nX: {{blank}} {{cut}} {{esc}}\n");
        let mut env = Variables::default();
        env.insert("pw", json!("Pä/s w+"), true);
        env.insert("blank", json!(" padded "), true);
        env.insert("cut", json!("front#rest"), true);
        env.insert("esc", json!("a%41b"), true);
        let root = Path::new("/w");
        let path = root.join("a.http");
        let r = resolve(&file.requests[0], &source(&file, &path, root, Some(&env))).unwrap();
        assert_eq!(r.mask(&r.url), "http://u:***@h/?t=***");
        for form in [
            "Pä/s w+",
            "P%C3%A4/s%20w+",
            "P%c3%a4%2fs+w%2b",
            // Inside another address' query.
            "P%25C3%25A4%252Fs%2520w%252B",
            "pä/S W+",
            "padded",
            "front",
            "a%41b",
            "aAb",
            "a%2541b",
        ] {
            assert_eq!(r.mask(&format!("<{form}>")), "<***>", "{form}");
        }
        assert_eq!(r.mask("nothing of it %zz %"), "nothing of it %zz %");
    }

    #[test]
    fn a_refusals_words_hold_no_private_value() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("w")).unwrap();
        std::fs::write(dir.path().join("s3cret.txt"), "x").unwrap();
        let root = dir.path().join("w");
        let path = root.join("a.http");
        let mut env = Variables::default();
        env.insert("k", json!("s3cret"), true);
        for text in [
            "POST http://h\n\n< ../{{k}}.txt\n",
            "POST http://h\n\n< ./{{k}}/gone\n",
            "GET {{k}}://h\n",
        ] {
            let file = parse(text);
            let refused =
                resolve(&file.requests[0], &source(&file, &path, &root, Some(&env))).unwrap_err();
            for words in [refused.to_string(), format!("{refused:?}")] {
                assert!(words.contains(MASK) && !words.contains("s3cret"), "{words}");
            }
        }
    }

    #[test]
    fn variables_that_multiply_or_name_themselves_are_refused() {
        // Ten uses a level: 10^8 at the bottom.
        let mut text = String::new();
        for n in 0..8 {
            let next = format!("{{{{v{}}}}}", n + 1).repeat(10);
            text.push_str(&format!("@v{n} = {next}\n"));
        }
        let root = Path::new("/w");
        let path = root.join("a.http");
        for last in ["@v8 = 0123456789\n", "@v8 =\n"] {
            let file = parse(&format!("{text}{last}GET http://h/{{{{v0}}}}\n"));
            let started = std::time::Instant::now();
            let refused =
                resolve(&file.requests[0], &source(&file, &path, root, None)).unwrap_err();
            assert_eq!(refused, Refusal::FilledTooLarge);
            assert!(refused.to_string().contains("more than 16 MiB"));
            assert!(started.elapsed() < Duration::from_secs(20));
        }
        // The same names used a few times are no matter.
        let file = parse(&format!("{text}@v8 = x\nGET http://h/{{{{v5}}}}\n"));
        let r = resolve(&file.requests[0], &source(&file, &path, root, None)).unwrap();
        assert_eq!(r.url.len(), "http://h/".len() + 1000);
        // Not sent with the braces in it.
        let file = parse("@a = {{b}}\n@b = {{a}}\nGET http://h/{{a}}\n");
        let refused = resolve(&file.requests[0], &source(&file, &path, root, None)).unwrap_err();
        assert!(matches!(refused, Refusal::Nested(_)));
        assert!(refused.to_string().contains("names itself"));
    }
}
