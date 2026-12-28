//! A `.http` or `.rest` file read tolerantly, every part with its chars.
//!
//! The format is the open one the JetBrains IDEs' HTTP client reads
//! (requests split by `###`, `Method Target Version`, headers, a blank
//! line, the body). Nothing here fails: a half-typed file gives the
//! requests it has so far, and what WEEP reads but does not run (a
//! response handler script, a response written to a file) is kept as a
//! [`Skipped`] with its reason, for the run to say.

use std::collections::HashMap;
use std::ops::Range;
use std::time::Duration;

/// A piece of the file's text with its char range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spanned {
    pub text: String,
    pub range: Range<usize>,
}

/// An in-place variable, `@name = value`: the file's own, for every
/// request in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: Spanned,
    pub value: Spanned,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub name: Spanned,
    pub value: Spanned,
}

/// A part of a request's body, in the file's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BodyPart {
    /// Lines typed in place, joined by line feeds (a multipart body's by
    /// CRLF). A blank line next to a file part is among them.
    Text(Spanned),
    /// `< path`: the file's bytes as they are. `<@ path`: its text with
    /// the variables put in (`substitute`).
    File { path: Spanned, substitute: bool },
}

/// What a request's comment tags ask (`# @no-redirect`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tags {
    pub no_redirect: bool,
    /// Read and kept; WEEP writes no history, so it changes nothing.
    pub no_log: bool,
    /// Read and kept; WEEP keeps no cookies, so it changes nothing.
    pub no_cookie_jar: bool,
    pub no_auto_encoding: bool,
    /// `@timeout`: the wait for the response.
    pub timeout: Option<Duration>,
    /// `@connection-timeout`: the wait for the connection.
    pub connection_timeout: Option<Duration>,
}

/// What kind of thing WEEP read and does not run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkippedKind {
    /// `< {% ... %}` before the request.
    PreRequestScript,
    /// `> {% ... %}` after it.
    ResponseHandler,
    /// `> path.js`.
    HandlerFile,
    /// `>> path` or `>>! path`.
    ResponseToFile,
    /// `<> path`: a response kept by an IDE's history.
    ResponseReference,
    /// `import file` or `run name`.
    Import,
    /// A line among the headers that is no header.
    NotAHeader,
}

impl SkippedKind {
    /// Why, in WEEP's words.
    pub fn reason(self) -> &'static str {
        match self {
            SkippedKind::PreRequestScript => {
                "a pre-request script is not run: WEEP runs no JavaScript"
            }
            SkippedKind::ResponseHandler => {
                "a response handler script is not run: WEEP runs no JavaScript"
            }
            SkippedKind::HandlerFile => {
                "a response handler file is not run: WEEP runs no JavaScript"
            }
            SkippedKind::ResponseToFile => {
                "the response is not written to a file: WEEP shows it and writes nothing"
            }
            SkippedKind::ResponseReference => {
                "a reference to a kept response is passed over: WEEP keeps no history"
            }
            SkippedKind::Import => "an import or a run of another file's requests is passed over",
            SkippedKind::NotAHeader => "a line among the headers that is no header is passed over",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub kind: SkippedKind,
    pub range: Range<usize>,
    /// The 0-based row it starts on.
    pub row: usize,
}

/// One request of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// Its place among the file's requests, from 1.
    pub number: usize,
    /// From `### name`, `# @name name` or `# @name = name`.
    pub name: Option<Spanned>,
    /// The request line's chars and its 0-based row: where the run icon
    /// stands.
    pub line: Range<usize>,
    pub row: usize,
    /// From the request line to the end of its body or last line.
    pub range: Range<usize>,
    /// None for the short form (a target alone), which is a GET.
    pub method: Option<Spanned>,
    /// The target as written, its continuation lines joined.
    pub target: Spanned,
    /// `HTTP/1.1`, where written.
    pub version: Option<Spanned>,
    pub headers: Vec<Header>,
    pub body: Vec<BodyPart>,
    pub tags: Tags,
    pub skipped: Vec<Skipped>,
    /// Whether the first `Content-Type` names a `multipart/` body, whose
    /// lines and parts are joined by CRLF.
    pub(crate) multipart: bool,
}

impl Request {
    /// The method sent: the written one, else GET.
    pub fn method_name(&self) -> &str {
        self.method.as_ref().map_or("GET", |m| m.text.as_str())
    }

    /// The request line as written (never a resolved value): what may be
    /// shown where a secret must not be.
    pub fn written(&self) -> String {
        format!("{} {}", self.method_name(), self.target.text)
    }

    /// A header's value as written, by its name without regard to case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|h| h.name.text.eq_ignore_ascii_case(name))
            .map(|h| h.value.text.as_str())
    }
}

/// A file's requests and in-place variables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpFile {
    pub variables: Vec<Variable>,
    pub requests: Vec<Request>,
    /// What was skipped outside any request.
    pub skipped: Vec<Skipped>,
}

/// How a row names one of a file's requests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Name(String),
    /// `#3`: the third request.
    Number(usize),
}

impl Pick {
    /// `#3` is a number, anything else a name.
    pub fn parse(text: &str) -> Pick {
        text.strip_prefix('#')
            .and_then(|n| n.parse().ok())
            .map_or_else(|| Pick::Name(text.to_string()), Pick::Number)
    }

    pub fn text(&self) -> String {
        match self {
            Pick::Name(name) => name.clone(),
            Pick::Number(n) => format!("#{n}"),
        }
    }
}

impl HttpFile {
    /// The request a pick names: the first of that name, or the one at
    /// that place.
    pub fn pick(&self, pick: &Pick) -> Option<&Request> {
        match pick {
            Pick::Name(name) => self
                .requests
                .iter()
                .find(|r| r.name.as_ref().is_some_and(|n| n.text == *name)),
            Pick::Number(n) => self.requests.iter().find(|r| r.number == *n),
        }
    }

    /// What names `request` among the file's: its name where it has one
    /// that no other request has, else its place.
    pub fn pick_of(&self, request: &Request) -> Pick {
        let name = request.name.as_ref().map(|n| n.text.as_str());
        let named = |r: &&Request| r.name.as_ref().map(|n| n.text.as_str()) == name;
        pick(request, self.requests.iter().filter(named).count())
    }

    /// [`HttpFile::pick_of`] for every request, in order: the names are
    /// counted once.
    pub fn picks(&self) -> Vec<Pick> {
        let mut named: HashMap<&str, usize> = HashMap::new();
        for name in self.requests.iter().filter_map(|r| r.name.as_ref()) {
            *named.entry(name.text.as_str()).or_default() += 1;
        }
        self.requests
            .iter()
            .map(|r| {
                let count = r.name.as_ref().and_then(|n| named.get(n.text.as_str()));
                pick(r, count.copied().unwrap_or(0))
            })
            .collect()
    }

    /// The value of in-place variable `name`: the last one written.
    pub fn variable(&self, name: &str) -> Option<&str> {
        self.variables
            .iter()
            .rev()
            .find(|v| v.name.text == name)
            .map(|v| v.value.text.as_str())
    }
}

/// What names `request`, `named` requests of the file having its name.
fn pick(request: &Request, named: usize) -> Pick {
    match &request.name {
        Some(name) if named == 1 && !name.text.starts_with('#') => Pick::Name(name.text.clone()),
        _ => Pick::Number(request.number),
    }
}

/// The methods a request line may start with. The last three are other
/// protocols' words in the format; WEEP reads them and sends none.
pub const METHODS: &[&str] = &[
    "GET",
    "HEAD",
    "POST",
    "PUT",
    "DELETE",
    "CONNECT",
    "PATCH",
    "OPTIONS",
    "TRACE",
    "GRAPHQL",
    "WEBSOCKET",
    "GRPC",
];

struct Line<'a> {
    /// The char the line starts at.
    start: usize,
    row: usize,
    /// Without its line end.
    text: &'a str,
}

impl Line<'_> {
    fn len(&self) -> usize {
        self.text.chars().count()
    }
    fn end(&self) -> usize {
        self.start + self.len()
    }
}

fn lines(text: &str) -> Vec<Line<'_>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (row, raw) in text.split('\n').enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        out.push(Line {
            start,
            row,
            text: line,
        });
        start += raw.chars().count() + 1;
    }
    out
}

/// `text[from..]` without the blanks at both ends, with its chars; `from`
/// is in chars of the line.
fn trimmed(line: &Line<'_>, from: usize, to: usize) -> Spanned {
    let chars: Vec<char> = line.text.chars().collect();
    let to = to.min(chars.len());
    let mut a = from.min(to);
    let mut b = to;
    while a < b && chars[a].is_whitespace() {
        a += 1;
    }
    while b > a && chars[b - 1].is_whitespace() {
        b -= 1;
    }
    Spanned {
        text: chars[a..b].iter().collect(),
        range: line.start + a..line.start + b,
    }
}

fn is_separator(text: &str) -> bool {
    text.starts_with("###")
}

/// A comment line's text after its mark, if it is one.
fn comment(text: &str) -> Option<&str> {
    let t = text.trim_start();
    t.strip_prefix("//").or_else(|| t.strip_prefix('#'))
}

/// `600`, `100 ms`, `5 m`, `2s`: seconds unless a unit says otherwise.
fn duration(text: &str) -> Option<Duration> {
    let text = text.trim();
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    // More than a number holds is a long time, not none; the sender caps
    // it (`send::MAX_WAIT`).
    let n: u64 = text[..digits].parse().unwrap_or(u64::MAX);
    match text[digits..].trim() {
        "" | "s" => Some(Duration::from_secs(n)),
        "ms" => Some(Duration::from_millis(n)),
        "m" => Some(Duration::from_secs(n.saturating_mul(60))),
        _ => None,
    }
}

/// `HTTP/1.1 200 OK`: a version, then a status of three digits.
pub fn is_status_line(text: &str) -> bool {
    let mut words = text.split_whitespace();
    words.next().is_some_and(version_word)
        && words
            .next()
            .is_some_and(|w| w.len() == 3 && w.chars().all(|c| c.is_ascii_digit()))
}

fn version_word(word: &str) -> bool {
    word.strip_prefix("HTTP/")
        .is_some_and(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

fn header_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c))
}

#[derive(PartialEq)]
enum State {
    /// Before a request line.
    Before,
    /// After it, among the headers.
    Headers,
    Body,
}

struct Pending {
    name: Option<Spanned>,
    tags: Tags,
    skipped: Vec<Skipped>,
}

impl Pending {
    fn new() -> Pending {
        Pending {
            name: None,
            tags: Tags::default(),
            skipped: Vec::new(),
        }
    }
}

/// What a request's body is made of, line by line.
enum Piece<'a> {
    /// A line with its chars.
    Line(usize, usize, &'a str),
    File {
        path: Spanned,
        substitute: bool,
    },
    /// Something that is not the body's stood here: the text before it and
    /// the text after it are two parts.
    Break,
}

impl Piece<'_> {
    fn blank(&self) -> bool {
        match self {
            Piece::Line(_, _, text) => text.trim().is_empty(),
            Piece::File { .. } => false,
            Piece::Break => true,
        }
    }
}

/// Puts the body's pieces into `request` as its parts. Blank lines at the
/// whole body's two ends are not the body's; one between text and a file
/// is.
fn body_parts(pieces: &mut Vec<Piece<'_>>, request: &mut Request) {
    let from = pieces.iter().take_while(|p| p.blank()).count();
    let after = pieces[from..]
        .iter()
        .rev()
        .take_while(|p| p.blank())
        .count();
    pieces.truncate(pieces.len() - after);
    pieces.drain(..from);
    if request.multipart {
        multipart_pieces(pieces, request.header("content-type").unwrap_or(""));
    }
    fn text(lines: &mut Vec<(usize, usize, &str)>, request: &mut Request) {
        if let (Some(first), Some(last)) = (lines.first(), lines.last()) {
            let joint = if request.multipart { "\r\n" } else { "\n" };
            let text = lines.iter().map(|l| l.2).collect::<Vec<_>>().join(joint);
            request.range.end = request.range.end.max(last.1);
            request.body.push(BodyPart::Text(Spanned {
                text,
                range: first.0..last.1,
            }));
        }
        lines.clear();
    }
    let mut lines = Vec::new();
    for piece in pieces.drain(..) {
        match piece {
            Piece::Line(start, end, line) => lines.push((start, end, line)),
            Piece::File { path, substitute } => {
                text(&mut lines, request);
                request.body.push(BodyPart::File { path, substitute });
            }
            Piece::Break => text(&mut lines, request),
        }
    }
    text(&mut lines, request);
}

/// What the format's own multipart form holds beside the message: a `//`
/// line over a part's content is a comment, and blank lines between a
/// part's file and the next boundary only set the two apart (sent, they
/// would be the file's last bytes).
fn multipart_pieces(pieces: &mut Vec<Piece<'_>>, content_type: &str) {
    let boundary = content_type
        .split(';')
        .filter_map(|p| p.split_once('='))
        .find(|(key, _)| key.trim().eq_ignore_ascii_case("boundary"))
        .map(|(_, value)| value.trim().trim_matches('"'))
        // One a variable gives is not known here.
        .filter(|value| !value.is_empty() && !value.contains("{{"))
        .unwrap_or("");
    let delimiter = format!("--{boundary}");
    #[derive(PartialEq)]
    enum At {
        Headers,
        /// Nothing of the part's content was read yet.
        Content,
        Inside,
        /// After a file, over so many blank lines.
        File(usize),
    }
    let mut at = At::Inside;
    let mut out: Vec<Piece<'_>> = Vec::with_capacity(pieces.len());
    for piece in pieces.drain(..) {
        let Piece::Line(_, _, line) = &piece else {
            at = match (&piece, at) {
                (Piece::File { .. }, _) => At::File(0),
                (_, At::File(_)) => At::Inside,
                (_, at) => at,
            };
            out.push(piece);
            continue;
        };
        let blank = line.trim().is_empty();
        if line.starts_with(&delimiter) {
            if let At::File(blanks) = at {
                out.truncate(out.len() - blanks);
            }
            at = At::Headers;
        } else if at == At::Headers {
            if blank {
                at = At::Content;
            }
        } else if at == At::Content && line.starts_with("//") {
            out.push(Piece::Break);
            continue;
        } else if let (At::File(blanks), true) = (&at, blank) {
            at = At::File(blanks + 1);
        } else {
            at = At::Inside;
        }
        out.push(piece);
    }
    *pieces = out;
}

/// Reads a file's text.
pub fn parse(text: &str) -> HttpFile {
    let lines = lines(text);
    let mut file = HttpFile::default();
    let mut state = State::Before;
    let mut pending = Pending::new();
    let mut current: Option<Request> = None;
    // What the current request's body is made of so far.
    let mut body: Vec<Piece<'_>> = Vec::new();
    // Whether the current request's `Content-Type` was read.
    let mut content_type = false;
    let mut i = 0;

    // Every step here is linear in the text: the app reads a request file
    // on the main thread as it opens and after each edit.
    fn finish(file: &mut HttpFile, current: &mut Option<Request>, body: &mut Vec<Piece<'_>>) {
        if let Some(mut request) = current.take() {
            body_parts(body, &mut request);
            // A response's status line (`HTTP/1.1 200 OK`) with what is
            // under it is no request: nothing to run, no icon. WEEP's own
            // response documents are such text.
            if request.method.is_none() && is_status_line(&request.target.text) {
                return;
            }
            request.number = file.requests.len() + 1;
            file.requests.push(request);
        }
    }

    while i < lines.len() {
        let line = &lines[i];
        let text = line.text;
        i += 1;

        if is_separator(text) {
            finish(&mut file, &mut current, &mut body);
            file.skipped.append(&mut pending.skipped);
            pending = Pending::new();
            let name = trimmed(
                line,
                text.chars().take_while(|c| *c == '#').count(),
                usize::MAX,
            );
            if !name.text.is_empty() {
                pending.name = Some(name);
            }
            state = State::Before;
            continue;
        }

        // A script block, `{%` to `%}`, on one line or many: where it
        // ends, and the chars it covers.
        let script_end = |from_row: usize| -> (usize, usize) {
            let mut j = from_row;
            loop {
                let l = &lines[j];
                let after_open = if j == from_row {
                    l.text.find("{%").map_or(0, |p| p + 2)
                } else {
                    0
                };
                if l.text[after_open.min(l.text.len())..].contains("%}") || j + 1 >= lines.len() {
                    return (j + 1, l.end());
                }
                // A separator ends a script left open.
                if j > from_row && is_separator(l.text) {
                    return (j, lines[j - 1].end());
                }
                j += 1;
            }
        };

        match state {
            State::Before => {
                let t = text.trim_start();
                if t.is_empty() {
                    continue;
                }
                if let Some(rest) = comment(text) {
                    let rest = rest.trim();
                    if let Some(tag) = rest.strip_prefix('@') {
                        let (word, value) = tag
                            .split_once(|c: char| c.is_whitespace() || c == '=')
                            .unwrap_or((tag, ""));
                        let value = value.trim().trim_start_matches('=').trim();
                        match word {
                            "name" if !value.is_empty() => {
                                let at = text.rfind(value).unwrap_or(0);
                                let from = text[..at].chars().count();
                                pending.name = Some(trimmed(line, from, usize::MAX));
                            }
                            "no-redirect" => pending.tags.no_redirect = true,
                            "no-log" => pending.tags.no_log = true,
                            "no-cookie-jar" => pending.tags.no_cookie_jar = true,
                            "no-auto-encoding" => pending.tags.no_auto_encoding = true,
                            "timeout" => pending.tags.timeout = duration(value),
                            "connection-timeout" => {
                                pending.tags.connection_timeout = duration(value)
                            }
                            _ => {}
                        }
                    }
                    continue;
                }
                if let Some(after) = t.strip_prefix('@') {
                    if let Some((name, _)) = after.split_once('=') {
                        let lead = text.chars().count() - t.chars().count();
                        let name_len = name.chars().count();
                        let name = trimmed(line, lead + 1, lead + 1 + name_len);
                        let value = trimmed(line, lead + 2 + name_len, usize::MAX);
                        if !name.text.is_empty() && !name.text.contains(char::is_whitespace) {
                            file.variables.push(Variable { name, value });
                            continue;
                        }
                    }
                }
                if t.starts_with('<') && t[1..].trim_start().starts_with("{%") {
                    let (next, end) = script_end(i - 1);
                    pending.skipped.push(Skipped {
                        kind: SkippedKind::PreRequestScript,
                        range: line.start..end,
                        row: line.row,
                    });
                    i = next;
                    continue;
                }
                let first = t.split_whitespace().next().unwrap_or("");
                if (first == "import" || first == "run") && t.split_whitespace().count() > 1 {
                    pending.skipped.push(Skipped {
                        kind: SkippedKind::Import,
                        range: line.start..line.end(),
                        row: line.row,
                    });
                    continue;
                }
                // The request line.
                let lead = text.chars().count() - t.chars().count();
                let words: Vec<(usize, &str)> = {
                    let mut out = Vec::new();
                    let mut at = lead;
                    for word in t.split(' ') {
                        if !word.trim().is_empty() {
                            out.push((at, word.trim()));
                        }
                        at += word.chars().count() + 1;
                    }
                    out
                };
                let mut rest = &words[..];
                let mut method = None;
                if rest.len() > 1 && METHODS.contains(&rest[0].1) {
                    let (at, word) = rest[0];
                    method = Some(trimmed(line, at, at + word.chars().count()));
                    rest = &rest[1..];
                }
                let mut version = None;
                if rest.len() > 1 && version_word(rest[rest.len() - 1].1) {
                    let (at, word) = rest[rest.len() - 1];
                    version = Some(trimmed(line, at, at + word.chars().count()));
                    rest = &rest[..rest.len() - 1];
                }
                let target = match (rest.first(), rest.last()) {
                    (Some(a), Some(b)) => trimmed(line, a.0, b.0 + b.1.chars().count()),
                    _ => trimmed(line, lead, usize::MAX),
                };
                let taken = std::mem::replace(&mut pending, Pending::new());
                current = Some(Request {
                    number: file.requests.len() + 1,
                    name: taken.name,
                    line: line.start + lead..line.end(),
                    row: line.row,
                    range: line.start + lead..line.end(),
                    method,
                    target,
                    version,
                    headers: Vec::new(),
                    body: Vec::new(),
                    tags: taken.tags,
                    skipped: taken.skipped,
                    multipart: false,
                });
                content_type = false;
                state = State::Headers;
            }
            State::Headers | State::Body => {
                let request = current.as_mut().expect("a request line was read");
                let t = text.trim_start();
                let in_headers = state == State::Headers;
                if in_headers && t.is_empty() {
                    state = State::Body;
                    continue;
                }
                // What stands after a request in either place.
                let skip = |kind, range: Range<usize>, body: &mut Vec<_>, request: &mut Request| {
                    body.push(Piece::Break);
                    request.range.end = request.range.end.max(range.end);
                    request.skipped.push(Skipped {
                        kind,
                        range,
                        row: line.row,
                    });
                };
                if t.starts_with(">>") {
                    skip(
                        SkippedKind::ResponseToFile,
                        line.start..line.end(),
                        &mut body,
                        request,
                    );
                    state = State::Body;
                    continue;
                }
                if t.starts_with("<>") {
                    skip(
                        SkippedKind::ResponseReference,
                        line.start..line.end(),
                        &mut body,
                        request,
                    );
                    state = State::Body;
                    continue;
                }
                if let Some(after) = t.strip_prefix('>') {
                    if after.trim_start().starts_with("{%") {
                        let (next, end) = script_end(i - 1);
                        skip(
                            SkippedKind::ResponseHandler,
                            line.start..end,
                            &mut body,
                            request,
                        );
                        i = next;
                        state = State::Body;
                        continue;
                    }
                    if after.starts_with(' ') && !after.trim().is_empty() {
                        skip(
                            SkippedKind::HandlerFile,
                            line.start..line.end(),
                            &mut body,
                            request,
                        );
                        state = State::Body;
                        continue;
                    }
                }
                if in_headers {
                    if comment(text).is_some() {
                        continue;
                    }
                    // The target goes on over indented lines.
                    if request.headers.is_empty() && text.starts_with([' ', '\t']) {
                        let more = trimmed(line, 0, usize::MAX);
                        request.target.text.push_str(&more.text);
                        request.target.range.end = more.range.end;
                        request.range.end = line.end();
                        continue;
                    }
                    if let Some((name, _)) = text.split_once(':') {
                        if header_name(name.trim()) {
                            let n = name.chars().count();
                            let value = trimmed(line, n + 1, usize::MAX);
                            if !content_type && name.trim().eq_ignore_ascii_case("content-type") {
                                content_type = true;
                                let kind = value.text.to_ascii_lowercase();
                                request.multipart = kind.starts_with("multipart/");
                            }
                            request.headers.push(Header {
                                name: trimmed(line, 0, n),
                                value,
                            });
                            request.range.end = line.end();
                            continue;
                        }
                    }
                    request.range.end = line.end();
                    request.skipped.push(Skipped {
                        kind: SkippedKind::NotAHeader,
                        range: line.start..line.end(),
                        row: line.row,
                    });
                    continue;
                }
                // The body.
                if let Some(after) = t.strip_prefix('<') {
                    let (substitute, after) = match after.strip_prefix('@') {
                        Some(a) => (true, a),
                        None => (false, after),
                    };
                    if after.starts_with(' ') && !after.trim().is_empty() {
                        let at = text.chars().count() - after.chars().count();
                        body.push(Piece::File {
                            path: trimmed(line, at, usize::MAX),
                            substitute,
                        });
                        request.range.end = line.end();
                        continue;
                    }
                }
                body.push(Piece::Line(line.start, line.end(), text));
            }
        }
    }
    finish(&mut file, &mut current, &mut body);
    file.skipped.append(&mut pending.skipped);
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slice(text: &str, range: &Range<usize>) -> String {
        text.chars().skip(range.start).take(range.len()).collect()
    }

    #[test]
    fn a_response_is_no_request() {
        let text = "### kept\nHTTP/1.1 200 OK\ncontent-type: application/json\n\n{\"a\": 1}\n\n###\nGET http://h/a HTTP/1.1\n\n### \nHTTP/2 404\n";
        let file = parse(text);
        assert_eq!(file.requests.len(), 1);
        assert_eq!(file.requests[0].number, 1);
        assert_eq!(file.requests[0].target.text, "http://h/a");
        assert!(is_status_line("HTTP/1.1 200 OK"));
        assert!(is_status_line("HTTP/2 204"));
        assert!(!is_status_line("HTTP/1.1"));
        assert!(!is_status_line("http://h/HTTP/1.1 200"));
        assert!(!is_status_line("HTTP/1.1 20 OK"));
    }

    #[test]
    fn a_file_of_requests_with_their_chars() {
        let text = "\
@host = example.org
# a comment
### login
// @no-redirect
# @timeout 5 m
POST https://{{host}}/login HTTP/1.1
Content-Type: application/json
X-Token: {{token}}

{
  \"user\": \"a\"
}

> {%
  client.global.set(\"t\", response.body.token);
%}

>> out.json

###
# @name second
https://{{host}}/a
    /b
    ?c=1

###
GET /only/path
Host: h.test
";
        let file = parse(text);
        assert_eq!(file.variables.len(), 1);
        assert_eq!(file.variables[0].name.text, "host");
        assert_eq!(file.variables[0].value.text, "example.org");
        assert_eq!(slice(text, &file.variables[0].value.range), "example.org");
        assert_eq!(file.requests.len(), 3);

        let login = &file.requests[0];
        assert_eq!(login.name.as_ref().unwrap().text, "login");
        assert_eq!(login.number, 1);
        assert_eq!(login.row, 5);
        assert_eq!(login.method_name(), "POST");
        assert_eq!(login.target.text, "https://{{host}}/login");
        assert_eq!(slice(text, &login.target.range), "https://{{host}}/login");
        assert_eq!(login.version.as_ref().unwrap().text, "HTTP/1.1");
        assert_eq!(
            slice(text, &login.line),
            "POST https://{{host}}/login HTTP/1.1"
        );
        assert_eq!(login.headers.len(), 2);
        assert_eq!(login.headers[1].name.text, "X-Token");
        assert_eq!(slice(text, &login.headers[1].value.range), "{{token}}");
        assert!(login.tags.no_redirect);
        assert_eq!(login.tags.timeout, Some(Duration::from_secs(300)));
        assert_eq!(
            login.body,
            vec![BodyPart::Text(Spanned {
                text: "{\n  \"user\": \"a\"\n}".into(),
                range: login.body_range().unwrap(),
            })]
        );
        assert_eq!(
            slice(text, &login.body_range().unwrap()),
            "{\n  \"user\": \"a\"\n}"
        );
        let kinds: Vec<SkippedKind> = login.skipped.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            [SkippedKind::ResponseHandler, SkippedKind::ResponseToFile]
        );
        assert!(slice(text, &login.skipped[0].range).starts_with("> {%"));
        assert!(slice(text, &login.skipped[0].range).ends_with("%}"));
        assert!(slice(text, &login.range).ends_with(">> out.json"));

        let second = &file.requests[1];
        assert_eq!(second.name.as_ref().unwrap().text, "second");
        assert_eq!(second.method, None);
        assert_eq!(second.method_name(), "GET");
        assert_eq!(second.target.text, "https://{{host}}/a/b?c=1");
        assert!(second.body.is_empty());

        let third = &file.requests[2];
        assert_eq!(third.name, None);
        assert_eq!(third.target.text, "/only/path");
        assert_eq!(third.header("host"), Some("h.test"));
        assert_eq!(third.written(), "GET /only/path");
    }

    impl Request {
        fn body_range(&self) -> Option<Range<usize>> {
            self.body.iter().find_map(|p| match p {
                BodyPart::Text(s) => Some(s.range.clone()),
                BodyPart::File { .. } => None,
            })
        }
    }

    #[test]
    fn a_body_from_files_and_text() {
        let file = parse(
            "POST http://h/up\nContent-Type: multipart/form-data; boundary=b\n\n--b\nContent-Disposition: form-data; name=\"f\"\n\n< ./in.txt\n--b--\n\n###\nPUT http://h\n\n<@ ./t.json\n",
        );
        let up = &file.requests[0];
        assert_eq!(up.body.len(), 3);
        // A multipart body's lines end as the wire's do.
        assert!(
            matches!(&up.body[0], BodyPart::Text(s) if s.text == "--b\r\nContent-Disposition: form-data; name=\"f\"\r\n")
        );
        assert!(
            matches!(&up.body[1], BodyPart::File { path, substitute: false } if path.text == "./in.txt")
        );
        assert!(matches!(&up.body[2], BodyPart::Text(s) if s.text == "--b--"));
        assert!(
            matches!(&file.requests[1].body[0], BodyPart::File { path, substitute: true } if path.text == "./t.json")
        );
    }

    #[test]
    fn half_typed_text_gives_what_it_has() {
        assert!(parse("").requests.is_empty());
        assert!(parse("###\n###\n# only comments\n").requests.is_empty());
        let file = parse("GET");
        assert_eq!(file.requests.len(), 1);
        assert_eq!(file.requests[0].target.text, "GET");
        let file = parse("POST http://h\nContent-Type\n\n{");
        assert_eq!(file.requests[0].headers.len(), 0);
        assert_eq!(file.requests[0].skipped[0].kind, SkippedKind::NotAHeader);
        assert!(matches!(&file.requests[0].body[0], BodyPart::Text(s) if s.text == "{"));
        // A script left open ends at the next separator.
        let file = parse("GET http://h\n\n> {%\n x\n###\nGET http://i\n");
        assert_eq!(file.requests.len(), 2);
        assert_eq!(file.requests[1].target.text, "http://i");
        // Windows line ends.
        let file = parse("GET http://h\r\nA: b\r\n\r\nbody\r\n");
        assert_eq!(file.requests[0].header("a"), Some("b"));
        assert!(matches!(&file.requests[0].body[0], BodyPart::Text(s) if s.text == "body"));
    }

    #[test]
    fn scripts_imports_and_tags_are_read_and_not_run() {
        let file = parse(
            "import ./other.http\n< {% request.variables.set(\"a\", 1) %}\n# @name = one\n# @no-log\n# @no-cookie-jar\n# @no-auto-encoding\n// @connection-timeout 100 ms\nGET http://h\n> ./handler.js\n<> 2024-01-01.200.json\n",
        );
        let one = &file.requests[0];
        assert_eq!(one.name.as_ref().unwrap().text, "one");
        assert!(one.tags.no_log && one.tags.no_cookie_jar && one.tags.no_auto_encoding);
        assert_eq!(
            one.tags.connection_timeout,
            Some(Duration::from_millis(100))
        );
        let kinds: Vec<SkippedKind> = one.skipped.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            [
                SkippedKind::Import,
                SkippedKind::PreRequestScript,
                SkippedKind::HandlerFile,
                SkippedKind::ResponseReference
            ]
        );
        for kind in kinds {
            assert!(!kind.reason().is_empty());
        }
    }

    #[test]
    fn a_request_is_picked_by_name_or_place() {
        let file = parse("### a\nGET http://h/1\n### a\nGET http://h/2\n### b\nGET http://h/3\n");
        assert_eq!(file.pick_of(&file.requests[0]), Pick::Number(1));
        assert_eq!(file.pick_of(&file.requests[2]), Pick::Name("b".into()));
        assert_eq!(file.pick(&Pick::parse("b")).unwrap().number, 3);
        assert_eq!(
            file.pick(&Pick::parse("#2")).unwrap().target.text,
            "http://h/2"
        );
        assert_eq!(file.pick(&Pick::parse("a")).unwrap().number, 1);
        assert!(file.pick(&Pick::parse("#9")).is_none());
        assert_eq!(Pick::parse("#2").text(), "#2");
    }

    /// The time `f` takes, the best of three.
    fn time(f: &dyn Fn()) -> Duration {
        (0..3)
            .map(|_| {
                let started = std::time::Instant::now();
                f();
                started.elapsed()
            })
            .min()
            .unwrap()
    }

    #[test]
    fn a_large_file_is_read_in_a_time_linear_in_its_size() {
        // One line many times over, in each place a line can stand. Eight
        // times the text: some 8 times the time where the reader is
        // linear, 64 where it is not.
        let head = "POST http://h\nContent-Type: a/b\n\n";
        let shapes: [(&str, String, &str); 9] = [
            ("blank lines of a body", head.into(), "\n"),
            ("body lines", head.into(), "a: b\n"),
            ("body files", format!("{head}x\n"), "< ./a\n"),
            ("headers", "GET http://h\n".into(), "A: b\n"),
            ("no headers", "GET http://h\n".into(), "nothing\n"),
            ("an address", "GET http://h\n".into(), "  /a\n"),
            ("named requests", String::new(), "### a b\nGET http://h\n"),
            ("open scripts", String::new(), "GET h\n> {% x\n###\n"),
            ("variables", String::new(), "@a = {{b}}\n"),
        ];
        for (what, start, line) in &shapes {
            let text = |n: usize| format!("{start}{}", line.repeat(n));
            let (small, large) = (text(20_000), text(160_000));
            let read = |text: &str| {
                let file = parse(text);
                assert_eq!(file.picks().len(), file.requests.len());
            };
            read(&small);
            let one = time(&|| read(&small));
            let eight = time(&|| read(&large));
            assert!(
                eight < one * 30 + Duration::from_millis(200),
                "{what}: {one:?}, then {eight:?} for 8 times the text"
            );
        }
    }

    #[test]
    fn blank_lines_round_a_body_are_not_its_own() {
        let file = parse("POST http://h\n\n\n \n\none\n\ntwo\n\n \n");
        assert!(
            matches!(&file.requests[0].body[..], [BodyPart::Text(s)] if s.text == "one\n\ntwo")
        );
        assert_eq!(file.picks(), [Pick::Number(1)]);
        assert!(parse("POST http://h\n\n\n\n").requests[0].body.is_empty());
    }

    #[test]
    fn a_time_past_any_number_is_a_long_one() {
        let file = parse("# @timeout 99999999999999999999999999 m\n# @connection-timeout 18446744073709551615\nGET http://h\n# @timeout\n");
        let tags = &file.requests[0].tags;
        assert_eq!(tags.timeout, Some(Duration::from_secs(u64::MAX)));
        assert_eq!(tags.connection_timeout, Some(Duration::from_secs(u64::MAX)));
        assert_eq!(duration("soon"), None);
        assert_eq!(duration(""), None);
    }
}
