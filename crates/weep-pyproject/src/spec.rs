//! What a requirement asks for: PEP 508's `name [extras] specifiers ;
//! marker` or `name @ url`, the names normalized as PEP 503 says, and the
//! choice among a project's releases by PEP 440's specifiers.
//!
//! The versions and specifiers themselves are `weep_toolchain::python::spec`'s
//! (the interpreter's `requires-python` is matched there): one reader of
//! PEP 440 for both. That reader lets a pre-release pass like any other
//! version (an interpreter is matched once installed); here PEP 440's rule
//! for choosing a release is added on top ([`best`]): a pre-release only when
//! a clause names one, or when nothing else matches (as pip and uv choose).

use std::ops::Range;
pub use weep_toolchain::python::spec::{Op, Specifier, Specifiers, Version};

/// A project's name as PEP 503 compares it: lower case, every run of
/// `-`, `_` and `.` one `-`.
pub fn normalize(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut sep = false;
    for c in name.chars() {
        if matches!(c, '-' | '_' | '.') {
            sep = true;
            continue;
        }
        if sep && !out.is_empty() {
            out.push('-');
        }
        sep = false;
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// Whether `name` is a project name PEP 508 allows: ASCII letters and
/// digits, with `-`, `_` and `.` inside.
pub fn valid_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.first().is_some_and(u8::is_ascii_alphanumeric)
        && b.last().is_some_and(u8::is_ascii_alphanumeric)
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
}

/// Where a requirement's distribution comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A registry: the index chooses among its releases.
    Registry,
    /// A URL (`name @ https://...`, `git+https://...`): never a registry's.
    Url(String),
    /// A file or folder on this machine.
    Path(String),
}

/// One PEP 508 requirement read from a string. Ranges are char offsets
/// into the string read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requirement {
    /// The name as written.
    pub name: String,
    pub name_range: Range<usize>,
    pub extras: Vec<String>,
    /// The specifiers' text as written (`>=1.2,<2`, parentheses left
    /// out), and its range. `None` with no specifier.
    pub specifier: Option<(String, Range<usize>)>,
    pub source: Source,
    /// The text after `;`.
    pub marker: Option<String>,
}

impl Requirement {
    /// The name, PEP 503's way.
    pub fn key(&self) -> String {
        normalize(&self.name)
    }

    /// The specifiers, `None` with none or when they do not parse.
    pub fn specifiers(&self) -> Option<Specifiers> {
        Specifiers::parse(&self.specifier.as_ref()?.0)
    }

    /// Whether specifier text is written that is no PEP 440 specifier.
    pub fn invalid_specifier(&self) -> bool {
        self.specifier
            .as_ref()
            .is_some_and(|(text, _)| Specifiers::parse(text).is_none())
    }
}

/// Whether `text` is a URL as a requirement writes one (`scheme://`, or
/// a VCS's `git+...`, or `file:`).
pub fn is_url(text: &str) -> bool {
    let t = text.trim();
    if t.starts_with("file:") {
        return true;
    }
    t.split_once("://").is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    })
}

/// Whether `text` is a path to a project or an archive rather than a
/// name: it starts as a path does or names an archive.
pub fn is_path(text: &str) -> bool {
    let t = text.trim();
    t.starts_with(['.', '/', '~', '\\'])
        || t.as_bytes().get(1) == Some(&b':')
        || t.contains('/')
        || [".whl", ".tar.gz", ".zip", ".tar.bz2", ".tgz"]
            .iter()
            .any(|ext| t.ends_with(ext))
}

/// Byte offset to char offset in `s`.
fn chars(s: &str, byte: usize) -> usize {
    s[..byte].chars().count()
}

/// Reads one PEP 508 requirement. `None` when it does not start with a
/// name (a URL or a path given bare is [`Source`]'s, read by the caller).
pub fn parse(text: &str) -> Option<Requirement> {
    let lead = text.len() - text.trim_start().len();
    let rest = &text[lead..];
    let name_len = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        .count();
    if name_len == 0 {
        return None;
    }
    let name = rest[..name_len].trim_end_matches(['-', '_', '.']);
    let name_end = lead + name.len();
    let mut pos = lead + name_len;
    let skip = |pos: &mut usize| {
        while text[*pos..].starts_with([' ', '\t']) {
            *pos += 1;
        }
    };
    skip(&mut pos);
    let mut extras = Vec::new();
    if text[pos..].starts_with('[') {
        let close = text[pos..].find(']').map_or(text.len(), |i| pos + i);
        extras = text[pos + 1..close]
            .split(',')
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .map(str::to_string)
            .collect();
        pos = (close + 1).min(text.len());
        skip(&mut pos);
    }
    let (body, marker) = match text[pos..].find(';') {
        Some(i) => (
            &text[pos..pos + i],
            Some(text[pos + i + 1..].trim().to_string()),
        ),
        None => (&text[pos..], None),
    };
    let mut out = Requirement {
        name: name.to_string(),
        name_range: chars(text, lead)..chars(text, name_end),
        extras,
        specifier: None,
        source: Source::Registry,
        marker,
    };
    if let Some(url) = body.trim_start().strip_prefix('@') {
        let url = url.trim();
        // `name @ url ; marker` wants a space before `;` when the URL
        // could hold one; a URL ending the text is whole.
        out.source = if is_url(url) {
            Source::Url(url.to_string())
        } else {
            Source::Path(url.to_string())
        };
        return Some(out);
    }
    let trimmed = body.trim_end();
    let (start, end) = match trimmed.trim_start().strip_prefix('(') {
        Some(inner) => {
            let start = pos + (trimmed.len() - inner.len());
            let inner = inner.strip_suffix(')').unwrap_or(inner);
            let inner_lead = inner.len() - inner.trim_start().len();
            (start + inner_lead, start + inner.trim_end().len())
        }
        None => {
            let s = pos + (body.len() - body.trim_start().len());
            (s, pos + trimmed.len())
        }
    };
    if end > start {
        out.specifier = Some((
            text[start..end].to_string(),
            chars(text, start)..chars(text, end),
        ));
    }
    Some(out)
}

/// Whether a specifier lets pre-releases in by naming one (`>=2.0b1`).
pub fn names_prerelease(specs: &Specifiers) -> bool {
    specs.0.iter().any(|s| s.version.is_pre())
}

/// The highest of `versions` that `specs` admit by PEP 440's rule for
/// choosing: a pre-release only when a clause names one, or when no final
/// release is admitted. `None` admits every version.
pub fn best<'a>(
    specs: Option<&Specifiers>,
    versions: impl Iterator<Item = &'a Version> + Clone,
) -> Option<&'a Version> {
    let admits = |v: &Version| specs.is_none_or(|s| s.contains(v));
    let pre_ok = specs.is_some_and(names_prerelease);
    versions
        .clone()
        .filter(|v| admits(v) && (pre_ok || !v.is_pre()))
        .max()
        .or_else(|| versions.filter(|v| admits(v)).max())
}

/// The specifier text that admits `to`, spelled like `old`. Each clause
/// that admits `to` already is kept; one that does not is rewritten with
/// its operator and as many numbers as were written: `==1.2.3` becomes
/// `==3.0.1`, `~=1.2` becomes `~=3.0`, `==1.*` becomes `==3.*`, an upper
/// bound `<2` becomes `<4` (the next major release) and `<=1.4` becomes
/// `<=3.0.1`. `None` when no rewrite admits it (`!=` names it, `===`, or
/// a pre-release).
pub fn bumped(old: &str, to: &Version) -> Option<String> {
    let specs = Specifiers::parse(old)?;
    if to.is_pre() || to.epoch != 0 {
        return None;
    }
    let parts = |n: usize| -> String {
        let mut r = to.release.clone();
        r.resize(n.max(1), 0);
        r.iter().map(u64::to_string).collect::<Vec<_>>().join(".")
    };
    let clauses: Vec<&str> = old
        .split(',')
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect();
    let mut out = Vec::new();
    for (clause, spec) in clauses.iter().zip(&specs.0) {
        if spec.contains(to) {
            out.push(clause.to_string());
            continue;
        }
        let written = spec.version.release.len();
        let text = match spec.op {
            Op::Equal { prefix: true } => format!("=={}.*", parts(written)),
            Op::Equal { prefix: false } => format!("=={}", parts(written.max(to.release.len()))),
            Op::Compatible => format!("~={}", parts(written.max(2))),
            Op::Ge => format!(">={}", parts(written)),
            Op::Lt => {
                let mut next = vec![to.release.first().copied().unwrap_or(0) + 1];
                next.resize(written.max(1), 0);
                let text: Vec<String> = next.iter().map(u64::to_string).collect();
                format!("<{}", text.join("."))
            }
            Op::Le => format!("<={to}"),
            Op::Gt | Op::NotEqual { .. } | Op::Arbitrary => return None,
        };
        out.push(text);
    }
    let text = out.join(",");
    Specifiers::parse(&text)
        .filter(|s| s.contains(to))
        .map(|_| text)
}

/// What a PEP 508 marker is evaluated against: the interpreter's version
/// (`python_version`, `python_full_version`) where its files say it, and
/// this machine's platform. What is not known leaves a comparison unknown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkerEnv {
    /// `X.Y`.
    pub python_version: Option<String>,
    /// `X.Y.Z`.
    pub python_full_version: Option<String>,
}

impl MarkerEnv {
    fn value(&self, var: &str) -> Option<String> {
        let os = std::env::consts::OS;
        match var {
            "python_version" => self.python_version.clone(),
            "python_full_version" => self.python_full_version.clone(),
            "sys_platform" => Some(
                match os {
                    "linux" => "linux",
                    "macos" => "darwin",
                    "windows" => "win32",
                    other => other,
                }
                .to_string(),
            ),
            "platform_system" => Some(
                match os {
                    "linux" => "Linux",
                    "macos" => "Darwin",
                    "windows" => "Windows",
                    other => other,
                }
                .to_string(),
            ),
            "os_name" => Some(if cfg!(windows) { "nt" } else { "posix" }.to_string()),
            // The interpreter's implementation, machine and the extras
            // asked for are not known from files: unknown.
            _ => None,
        }
    }
}

/// Whether a PEP 508 marker holds in `env`: `Some(true)` or
/// `Some(false)` where it can be told, `None` where it names what is not
/// known (`extra`, `implementation_name`, `platform_machine`) in a way
/// that decides it, or does not parse. `and` and `or` are three-valued: a
/// false `and` side makes it false, a true `or` side true.
pub fn marker_holds(marker: &str, env: &MarkerEnv) -> Option<bool> {
    marker_value(marker, env).map(|(value, _)| value)
}

/// What a marker asks about that can leave a requirement out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MarkerPart {
    /// `python_version`, `python_full_version`.
    Python,
    /// `sys_platform`, `platform_system`, `os_name`.
    Platform,
}

/// The parts of a marker that leave the requirement out of `env`: the
/// comparisons that are false and make the whole marker false (a false
/// side of an `and`, both sides of a false `or`), each part once, the
/// interpreter's before the platform's. `None` where the marker holds or
/// cannot be told ([`marker_holds`] is not `Some(false)`).
pub fn marker_left_out(marker: &str, env: &MarkerEnv) -> Option<Vec<MarkerPart>> {
    let (value, mut parts) = marker_value(marker, env)?;
    if value {
        return None;
    }
    parts.sort();
    parts.dedup();
    Some(parts)
}

fn marker_value(marker: &str, env: &MarkerEnv) -> Option<(bool, Vec<MarkerPart>)> {
    let tokens = marker_tokens(marker)?;
    let mut at = 0;
    let (value, parts) = marker_or(&tokens, &mut at, env)?;
    (at == tokens.len()).then_some(())?;
    Some((value?, parts))
}

fn marker_part(var: &str) -> Option<MarkerPart> {
    match var {
        "python_version" | "python_full_version" => Some(MarkerPart::Python),
        "sys_platform" | "platform_system" | "os_name" => Some(MarkerPart::Platform),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Word(String),
    Str(String),
    Op(String),
    Open,
    Close,
}

fn marker_tokens(text: &str) -> Option<Vec<Tok>> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' => i += 1,
            '(' => {
                out.push(Tok::Open);
                i += 1;
            }
            ')' => {
                out.push(Tok::Close);
                i += 1;
            }
            '"' | '\'' => {
                let end = chars[i + 1..].iter().position(|&d| d == c)? + i + 1;
                out.push(Tok::Str(chars[i + 1..end].iter().collect()));
                i = end + 1;
            }
            '<' | '>' | '=' | '!' | '~' => {
                let mut j = i;
                while j < chars.len() && matches!(chars[j], '<' | '>' | '=' | '!' | '~') {
                    j += 1;
                }
                out.push(Tok::Op(chars[i..j].iter().collect()));
                i = j;
            }
            c if c.is_ascii_alphanumeric() || c == '_' || c == '.' => {
                let mut j = i;
                while j < chars.len()
                    && (chars[j].is_ascii_alphanumeric() || matches!(chars[j], '_' | '.'))
                {
                    j += 1;
                }
                let word: String = chars[i..j].iter().collect();
                out.push(match word.as_str() {
                    "in" => Tok::Op("in".into()),
                    _ => Tok::Word(word),
                });
                i = j;
            }
            _ => return None,
        }
    }
    // `not in` as one operator.
    let mut joined: Vec<Tok> = Vec::new();
    for t in out {
        if t == Tok::Op("in".into()) && joined.last() == Some(&Tok::Word("not".into())) {
            joined.pop();
            joined.push(Tok::Op("not in".into()));
        } else {
            joined.push(t);
        }
    }
    Some(joined)
}

/// A marker's value with the parts that make it false (empty unless it
/// is false).
type Told = (Option<bool>, Vec<MarkerPart>);

/// `Some((None, _))`: parsed, value unknown; `None`: does not parse.
fn marker_or(t: &[Tok], at: &mut usize, env: &MarkerEnv) -> Option<Told> {
    let (mut value, mut parts) = marker_and(t, at, env)?;
    while t.get(*at) == Some(&Tok::Word("or".into())) {
        *at += 1;
        let (next, more) = marker_and(t, at, env)?;
        parts.extend(more);
        value = match (value, next) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (Some(false), Some(false)) => Some(false),
            _ => None,
        };
        // Every side of a false `or` left it out; a true one, none.
        if value != Some(false) {
            parts.clear();
        }
    }
    Some((value, parts))
}

fn marker_and(t: &[Tok], at: &mut usize, env: &MarkerEnv) -> Option<Told> {
    let (mut value, mut parts) = marker_atom(t, at, env)?;
    while t.get(*at) == Some(&Tok::Word("and".into())) {
        *at += 1;
        let (next, more) = marker_atom(t, at, env)?;
        // The false sides' parts (a side that holds has none).
        parts.extend(more);
        value = match (value, next) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (Some(true), Some(true)) => Some(true),
            _ => None,
        };
    }
    Some((value, parts))
}

fn marker_atom(t: &[Tok], at: &mut usize, env: &MarkerEnv) -> Option<Told> {
    if t.get(*at) == Some(&Tok::Open) {
        *at += 1;
        let value = marker_or(t, at, env)?;
        if t.get(*at) != Some(&Tok::Close) {
            return None;
        }
        *at += 1;
        return Some(value);
    }
    let side = |tok: Option<&Tok>| -> Option<(Option<String>, bool, Option<MarkerPart>)> {
        match tok? {
            Tok::Str(s) => Some((Some(s.clone()), false, None)),
            Tok::Word(w) => Some((env.value(w), w.contains("version"), marker_part(w))),
            _ => None,
        }
    };
    let (left, lv, lp) = side(t.get(*at))?;
    let Some(Tok::Op(op)) = t.get(*at + 1) else {
        return None;
    };
    let (right, rv, rp) = side(t.get(*at + 2))?;
    *at += 3;
    let (Some(left), Some(right)) = (left, right) else {
        return Some((None, Vec::new()));
    };
    let value = compare(&left, op, &right, lv || rv);
    let parts = if value == Some(false) {
        lp.into_iter().chain(rp).collect()
    } else {
        Vec::new()
    };
    Some((value, parts))
}

/// A marker's comparison: as versions where a side is a version variable
/// and both parse, else as strings (`in`, `==`, `!=` only).
fn compare(left: &str, op: &str, right: &str, versions: bool) -> Option<bool> {
    match op {
        "in" => return Some(right.contains(left)),
        "not in" => return Some(!right.contains(left)),
        _ => {}
    }
    if versions {
        if let Some(l) = Version::parse(left) {
            if let Some(spec) = Specifiers::parse(&format!("{op}{right}")) {
                return Some(spec.contains(&l));
            }
        }
    }
    match op {
        "==" | "===" => Some(left == right),
        "!=" => Some(left != right),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    fn cut(text: &str, r: &Range<usize>) -> String {
        text.chars().skip(r.start).take(r.len()).collect()
    }

    #[test]
    fn names_normalize_as_pep_503_says() {
        for (name, key) in [
            ("Flask", "flask"),
            ("zope.interface", "zope-interface"),
            ("typing__extensions", "typing-extensions"),
            ("Foo-_.Bar", "foo-bar"),
            ("ruamel.yaml.clib", "ruamel-yaml-clib"),
        ] {
            assert_eq!(normalize(name), key);
        }
        assert!(valid_name("a") && valid_name("zope.interface") && valid_name("A1_b"));
        for bad in ["", "-a", "a-", "a b", "naïve", "a/b"] {
            assert!(!valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn requirements_as_pep_508_writes_them() {
        let text = "requests [security, socks] >= 2.8.1, == 2.8.* ; python_version < \"2.7\"";
        let r = parse(text).unwrap();
        assert_eq!(cut(text, &r.name_range), "requests");
        assert_eq!(r.extras, ["security", "socks"]);
        let (spec, range) = r.specifier.clone().unwrap();
        assert_eq!(spec, ">= 2.8.1, == 2.8.*");
        assert_eq!(cut(text, &range), spec);
        assert_eq!(r.marker.as_deref(), Some("python_version < \"2.7\""));
        assert!(r.specifiers().is_some() && !r.invalid_specifier());

        let paren = parse("name (>=1.0)").unwrap();
        assert_eq!(paren.specifier.unwrap().0, ">=1.0");
        let bare = parse("  Django").unwrap();
        assert_eq!(
            (bare.name_range.clone(), bare.specifier.clone()),
            (2..8, None)
        );
        assert_eq!(bare.key(), "django");
        let url = parse("pip @ https://github.com/pypa/pip/archive/1.3.1.zip").unwrap();
        assert_eq!(
            url.source,
            Source::Url("https://github.com/pypa/pip/archive/1.3.1.zip".into())
        );
        let path = parse("mine @ ../mine").unwrap();
        assert_eq!(path.source, Source::Path("../mine".into()));
        // Half typed: a name with its separator, an operator alone.
        assert_eq!(parse("flask-").unwrap().name, "flask");
        let typing = parse("numpy>=").unwrap();
        assert!(typing.invalid_specifier());
        assert!(parse(">=1").is_none() && parse("").is_none());
        // A char before it counts once.
        let wide = parse("é").is_none();
        assert!(wide);
        let after = parse("x ==1.0 ; os_name == 'é'").unwrap();
        assert_eq!(after.specifier.unwrap().1, 2..7);
    }

    #[test]
    fn urls_and_paths_are_told_from_names() {
        for url in [
            "https://x/a.whl",
            "git+https://github.com/a/b@v1",
            "file:///tmp/a",
        ] {
            assert!(is_url(url), "{url}");
        }
        for path in [
            "./pkg",
            "../a",
            "/abs/x",
            "dist/a-1.0.tar.gz",
            "a-1.0-py3-none-any.whl",
        ] {
            assert!(is_path(path) && !is_url(path), "{path}");
        }
        assert!(!is_url("requests") && !is_path("requests>=2"));
    }

    #[test]
    fn the_best_release_leaves_pre_releases_out_unless_asked() {
        let all: Vec<Version> = ["1.0", "1.5", "2.0", "2.1rc1", "3.0a1"]
            .iter()
            .map(|s| v(s))
            .collect();
        let best_of = |spec: Option<&str>| {
            let specs = spec.map(|s| Specifiers::parse(s).unwrap());
            best(specs.as_ref(), all.iter()).map(Version::to_string)
        };
        assert_eq!(best_of(None).as_deref(), Some("2.0"));
        assert_eq!(best_of(Some(">=1,<2")).as_deref(), Some("1.5"));
        assert_eq!(best_of(Some(">=2.1rc1")).as_deref(), Some("3.0a1"));
        // Only pre-releases match: they are chosen.
        assert_eq!(best_of(Some(">2.0")).as_deref(), Some("3.0a1"));
        assert_eq!(best_of(Some(">=4")), None);
    }

    #[test]
    fn a_bump_keeps_the_operator_and_the_numbers_written() {
        let to = v("3.0.1");
        for (old, new) in [
            ("==1.2.3", Some("==3.0.1")),
            ("==1.2", Some("==3.0.1")),
            ("~=1.2", Some("~=3.0")),
            ("~=1.2.3", Some("~=3.0.1")),
            ("==1.*", Some("==3.*")),
            (">=1.2,<2", Some(">=1.2,<4")),
            (">=1.2, <2.0", Some(">=1.2,<4.0")),
            ("<=1.4", Some("<=3.0.1")),
            (">=4", Some(">=3")),
            ("!=3.0.1", None),
            ("===1.0", None),
            ("nonsense", None),
        ] {
            assert_eq!(bumped(old, &to).as_deref(), new, "{old}");
        }
        assert_eq!(bumped("==1.0", &v("2.0b1")), None);
    }

    #[test]
    fn markers_are_told_against_the_interpreter_and_the_platform() {
        let env = MarkerEnv {
            python_version: Some("3.13".into()),
            python_full_version: Some("3.13.1".into()),
        };
        let holds = |m: &str| marker_holds(m, &env);
        assert_eq!(holds("python_version < \"3.8\""), Some(false));
        assert_eq!(holds("python_version >= '3.10'"), Some(true));
        assert_eq!(holds("python_full_version == \"3.13.1\""), Some(true));
        assert_eq!(holds("python_version ~= \"3.11\""), Some(true));
        assert_eq!(
            holds("python_version < \"3.8\" or python_version >= \"3.12\""),
            Some(true)
        );
        assert_eq!(
            holds("(python_version < \"3.8\") and extra == \"x\""),
            Some(false)
        );
        // What files cannot tell.
        assert_eq!(holds("extra == \"test\""), None);
        assert_eq!(holds("platform_machine == \"x86_64\""), None);
        assert_eq!(holds("python_version > \"3.8\" and extra == \"x\""), None);
        assert_eq!(holds("python_version <"), None);
        let ours = if cfg!(windows) {
            "win32"
        } else if cfg!(target_os = "macos") {
            "darwin"
        } else {
            "linux"
        };
        assert_eq!(holds(&format!("sys_platform == \"{ours}\"")), Some(true));
        assert_eq!(holds("sys_platform == \"cygwin\""), Some(false));
        assert_eq!(
            holds("'linux' in sys_platform or 'win' in sys_platform or 'darwin' in sys_platform"),
            Some(true)
        );
        assert_eq!(holds("os_name not in \"nt posix\""), Some(false));
        // Unknown version: unknown.
        assert_eq!(
            marker_holds("python_version < \"3.8\"", &MarkerEnv::default()),
            None
        );
    }

    /// 2026-12-24: which part of a marker left the requirement out.
    #[test]
    fn a_false_marker_names_what_left_it_out() {
        use MarkerPart::{Platform, Python};
        let env = MarkerEnv {
            python_version: Some("3.13".into()),
            python_full_version: Some("3.13.1".into()),
        };
        let out = |m: &str| marker_left_out(m, &env);
        assert_eq!(out("python_version < \"3.11\""), Some(vec![Python]));
        assert_eq!(out("sys_platform == \"cygwin\""), Some(vec![Platform]));
        assert_eq!(out("platform_system == 'Plan9'"), Some(vec![Platform]));
        // An `and`: only the side that is false.
        assert_eq!(
            out("python_version >= \"3.8\" and sys_platform == \"cygwin\""),
            Some(vec![Platform])
        );
        assert_eq!(
            out("python_version < \"3.8\" and sys_platform == \"cygwin\""),
            Some(vec![Python, Platform])
        );
        // A false `or`: both sides; an unknown side beside a false one too.
        assert_eq!(
            out("sys_platform == \"cygwin\" or python_version < \"3.8\""),
            Some(vec![Python, Platform])
        );
        assert_eq!(
            out("(python_version < \"3.8\") and extra == \"x\""),
            Some(vec![Python])
        );
        // One that holds, or cannot be told, names nothing.
        assert_eq!(out("python_version >= \"3.8\""), None);
        assert_eq!(
            out("python_version < \"3.8\" or os_name == 'posix' or os_name == 'nt'"),
            None
        );
        assert_eq!(out("extra == \"test\""), None);
        assert_eq!(out("python_version <"), None);
    }
}
