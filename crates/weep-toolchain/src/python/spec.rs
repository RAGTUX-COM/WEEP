//! Versions and version specifiers as PEP 440 writes them, with no
//! dependency: `pyproject.toml`'s `requires-python` and a `.python-version`
//! that names a version are matched here.
//!
//! A [`Version`] is `[N!]N(.N)*[{a|b|rc}N][.postN][.devN][+local]`, with
//! the spellings PEP 440 normalises (`alpha`, `beta`, `c`, `pre`,
//! `preview`, `rev`, `r`, `-N` for a post-release, separators `.`, `-`, `_`
//! or none, a leading `v`, any case). [`Specifiers`] are comma-separated
//! clauses a version must all pass: `~=`, `==` (with `.*`), `!=` (with
//! `.*`), `<=`, `>=`, `<`, `>` and `===`.
//!
//! One rule differs from PEP 440 on purpose: a pre-release passes a
//! specifier like any other version. PEP 440 leaves pre-releases out
//! "unless they are already present on the system", and an interpreter is
//! matched here only once it is installed. The exclusive comparisons keep
//! their own rule: `<3.13` does not admit `3.13.0rc1`, `>3.12` does not
//! admit `3.12.post1`.

use std::cmp::Ordering;
use std::fmt;

/// A pre-release's phase, in PEP 440's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Phase {
    Alpha,
    Beta,
    Candidate,
}

impl Phase {
    fn letters(self) -> &'static str {
        match self {
            Phase::Alpha => "a",
            Phase::Beta => "b",
            Phase::Candidate => "rc",
        }
    }
}

/// A version as PEP 440 defines it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Version {
    pub epoch: u64,
    pub release: Vec<u64>,
    pub pre: Option<(Phase, u64)>,
    pub post: Option<u64>,
    pub dev: Option<u64>,
    /// The local label after `+`, lower case, as written (`""` for
    /// CPython's own development builds, which print `3.14.0a1+`).
    pub local: Option<String>,
}

impl Version {
    /// `major.minor.micro` with nothing more.
    pub fn new(release: &[u64]) -> Version {
        Version {
            release: release.to_vec(),
            ..Version::default()
        }
    }

    pub fn parse(text: &str) -> Option<Version> {
        let lower = text.trim().to_ascii_lowercase();
        let mut s = lower.strip_prefix('v').unwrap_or(&lower);
        let mut out = Version::default();
        if let Some((epoch, rest)) = s.split_once('!') {
            out.epoch = epoch.parse().ok()?;
            s = rest;
        }
        let (public, local) = match s.split_once('+') {
            Some((p, l)) => (p, Some(l)),
            None => (s, None),
        };
        if let Some(local) = local {
            let ok = local
                .split(['.', '-', '_'])
                .all(|part| part.bytes().all(|b| b.is_ascii_alphanumeric()));
            if !ok {
                return None;
            }
            out.local = Some(local.replace(['-', '_'], "."));
        }
        let mut rest = public;
        // The release: numbers separated by dots.
        loop {
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 {
                return None;
            }
            out.release.push(rest[..digits].parse().ok()?);
            rest = &rest[digits..];
            match rest.strip_prefix('.') {
                Some(after) if after.bytes().next().is_some_and(|b| b.is_ascii_digit()) => {
                    rest = after;
                }
                _ => break,
            }
        }
        // A pre-release.
        let sep = |s: &str| s.strip_prefix(['.', '-', '_']).unwrap_or(s).to_string();
        let after = sep(rest);
        for (words, phase) in [
            (&["alpha", "a"][..], Phase::Alpha),
            (&["beta", "b"][..], Phase::Beta),
            (&["preview", "pre", "rc", "c"][..], Phase::Candidate),
        ] {
            if let Some(word) = words.iter().find(|w| after.starts_with(*w)) {
                let (n, left) = number_after(&after[word.len()..]);
                out.pre = Some((phase, n));
                rest = &rest[rest.len() - left.len()..];
                break;
            }
        }
        // A post-release: `-N`, or `post`, `rev`, `r` with a number.
        if let Some(n) = rest
            .strip_prefix('-')
            .filter(|r| !r.is_empty() && r.bytes().take_while(u8::is_ascii_digit).count() > 0)
        {
            let digits = n.bytes().take_while(u8::is_ascii_digit).count();
            out.post = Some(n[..digits].parse().ok()?);
            rest = &n[digits..];
        } else {
            let after = sep(rest);
            if let Some(word) = ["post", "rev", "r"].iter().find(|w| after.starts_with(*w)) {
                let (n, left) = number_after(&after[word.len()..]);
                out.post = Some(n);
                rest = &rest[rest.len() - left.len()..];
            }
        }
        // A development release.
        let after = sep(rest);
        if let Some(tail) = after.strip_prefix("dev") {
            let (n, left) = number_after(tail);
            out.dev = Some(n);
            rest = &rest[rest.len() - left.len()..];
        }
        rest.is_empty().then_some(out)
    }

    /// The release padded with zeros (or cut) to `len` numbers.
    fn release_to(&self, len: usize) -> Vec<u64> {
        let mut r = self.release.clone();
        r.resize(len, 0);
        r
    }

    /// Whether it is a pre-release or a development release.
    pub fn is_pre(&self) -> bool {
        self.pre.is_some() || self.dev.is_some()
    }

    /// The version without its local label.
    fn public(&self) -> Version {
        Version {
            local: None,
            ..self.clone()
        }
    }

    /// The first two numbers, `3.12`, when there are two.
    pub fn minor(&self) -> Option<(u64, u64)> {
        Some((*self.release.first()?, *self.release.get(1)?))
    }

    /// PEP 440's order: release padded with zeros, then a development
    /// release before its pre-releases, the pre-releases, the final
    /// release, its post-releases; a development release just before what
    /// it develops; a local label after the same public version.
    fn key(&self) -> (u64, (u8, u64), Option<u64>, (u8, u64)) {
        let pre = match (self.pre, self.post, self.dev) {
            (Some((phase, n)), _, _) => (phase as u8 + 1, n),
            (None, None, Some(_)) => (0, 0),
            (None, _, _) => (4, 0),
        };
        let dev = match self.dev {
            Some(n) => (0, n),
            None => (1, 0),
        };
        (self.epoch, pre, self.post, dev)
    }
}

/// The number after a pre-, post- or development release's word (an
/// optional separator first; none means 0), and what is left.
fn number_after(s: &str) -> (u64, &str) {
    let t = s.strip_prefix(['.', '-', '_']).unwrap_or(s);
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return (0, s);
    }
    (t[..digits].parse().unwrap_or(u64::MAX), &t[digits..])
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let len = self.release.len().max(other.release.len());
        let (a, b) = (self.key(), other.key());
        a.0.cmp(&b.0)
            .then_with(|| self.release_to(len).cmp(&other.release_to(len)))
            .then_with(|| (a.1, a.2, a.3).cmp(&(b.1, b.2, b.3)))
            .then_with(|| self.local.cmp(&other.local))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.epoch != 0 {
            write!(f, "{}!", self.epoch)?;
        }
        let release: Vec<String> = self.release.iter().map(u64::to_string).collect();
        f.write_str(&release.join("."))?;
        if let Some((phase, n)) = self.pre {
            write!(f, "{}{n}", phase.letters())?;
        }
        if let Some(n) = self.post {
            write!(f, ".post{n}")?;
        }
        if let Some(n) = self.dev {
            write!(f, ".dev{n}")?;
        }
        if let Some(local) = &self.local {
            write!(f, "+{local}")?;
        }
        Ok(())
    }
}

/// A specifier's operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// `~=`
    Compatible,
    /// `==`, or `==` with `.*` when `prefix`.
    Equal {
        prefix: bool,
    },
    /// `!=`, or `!=` with `.*` when `prefix`.
    NotEqual {
        prefix: bool,
    },
    Le,
    Ge,
    Lt,
    Gt,
    /// `===`: the text, compared as text.
    Arbitrary,
}

/// One clause: an operator and a version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Specifier {
    pub op: Op,
    pub version: Version,
    /// The version as written (for `===`).
    pub text: String,
}

impl Specifier {
    pub fn parse(clause: &str) -> Option<Specifier> {
        let clause = clause.trim();
        let ops: [(&str, Op); 8] = [
            ("===", Op::Arbitrary),
            ("~=", Op::Compatible),
            ("==", Op::Equal { prefix: false }),
            ("!=", Op::NotEqual { prefix: false }),
            ("<=", Op::Le),
            (">=", Op::Ge),
            ("<", Op::Lt),
            (">", Op::Gt),
        ];
        let (word, mut op) = ops.into_iter().find(|(w, _)| clause.starts_with(w))?;
        let text = clause[word.len()..].trim();
        if op == Op::Arbitrary {
            return Some(Specifier {
                op,
                version: Version::parse(text).unwrap_or_default(),
                text: text.to_string(),
            });
        }
        let mut written = text;
        if let Some(stem) = text.strip_suffix(".*") {
            op = match op {
                Op::Equal { .. } => Op::Equal { prefix: true },
                Op::NotEqual { .. } => Op::NotEqual { prefix: true },
                _ => return None,
            };
            written = stem;
        }
        let version = Version::parse(written)?;
        let prefixed = matches!(
            op,
            Op::Equal { prefix: true } | Op::NotEqual { prefix: true }
        );
        if prefixed && (version.is_pre() || version.post.is_some() || version.local.is_some()) {
            return None;
        }
        if op == Op::Compatible && (version.release.len() < 2 || version.local.is_some()) {
            return None;
        }
        if !matches!(op, Op::Equal { .. } | Op::NotEqual { .. }) && version.local.is_some() {
            return None;
        }
        Some(Specifier {
            op,
            version,
            text: text.to_string(),
        })
    }

    pub fn contains(&self, v: &Version) -> bool {
        let spec = &self.version;
        match self.op {
            Op::Arbitrary => v.to_string().eq_ignore_ascii_case(&self.text),
            Op::Equal { prefix: true } => prefix_matches(spec, v),
            Op::NotEqual { prefix: true } => !prefix_matches(spec, v),
            Op::Equal { prefix: false } => equal(spec, v),
            Op::NotEqual { prefix: false } => !equal(spec, v),
            Op::Compatible => {
                let stem = Version {
                    epoch: spec.epoch,
                    release: spec.release[..spec.release.len() - 1].to_vec(),
                    ..Version::default()
                };
                v.public() >= *spec && prefix_matches(&stem, v)
            }
            Op::Le => v.public() <= *spec,
            Op::Ge => v.public() >= *spec,
            Op::Lt => {
                // Not a pre-release of the version named, unless it names
                // a pre-release itself.
                let same_release = v.epoch == spec.epoch
                    && v.release_to(spec.release.len().max(v.release.len()))
                        == spec.release_to(spec.release.len().max(v.release.len()));
                v.public() < *spec && !(!spec.is_pre() && v.is_pre() && same_release)
            }
            Op::Gt => {
                // Not a post-release of the version named, unless it names
                // one itself, nor a local build of it.
                let base = Version {
                    post: None,
                    dev: None,
                    local: None,
                    ..v.clone()
                };
                let post_of =
                    spec.post.is_none() && v.post.is_some() && base.cmp(spec) == Ordering::Equal;
                v.public() > *spec && !post_of
            }
        }
    }
}

/// `==` without `.*`: the same public version (zeros padded), and the same
/// local label when the specifier has one.
fn equal(spec: &Version, v: &Version) -> bool {
    match &spec.local {
        Some(_) => spec.cmp(v) == Ordering::Equal,
        None => v.public().cmp(spec) == Ordering::Equal,
    }
}

/// `==V.*`: the version's release starts with V's (zeros padded).
fn prefix_matches(spec: &Version, v: &Version) -> bool {
    v.epoch == spec.epoch && v.release_to(spec.release.len()) == spec.release
}

/// Comma-separated specifiers, all of which a version must pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Specifiers(pub Vec<Specifier>);

impl Specifiers {
    /// `None` when a clause is no specifier or there is none.
    pub fn parse(text: &str) -> Option<Specifiers> {
        let clauses: Vec<&str> = text
            .split(',')
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .collect();
        if clauses.is_empty() {
            return None;
        }
        clauses
            .into_iter()
            .map(Specifier::parse)
            .collect::<Option<Vec<_>>>()
            .map(Specifiers)
    }

    /// `==V.*` for a version written bare (`3.12` is any 3.12).
    pub fn prefix(version: &Version) -> Specifiers {
        let op = if version.is_pre() || version.post.is_some() {
            Op::Equal { prefix: false }
        } else {
            Op::Equal { prefix: true }
        };
        Specifiers(vec![Specifier {
            op,
            version: version.public(),
            text: version.to_string(),
        }])
    }

    pub fn contains(&self, v: &Version) -> bool {
        self.0.iter().all(|s| s.contains(v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    #[test]
    fn versions_parse_in_every_spelling_pep_440_normalises() {
        let table = [
            ("3.12.4", "3.12.4"),
            ("v3.12", "3.12"),
            ("3.13.0rc1", "3.13.0rc1"),
            ("3.13.0-RC.1", "3.13.0rc1"),
            ("3.13.0c1", "3.13.0rc1"),
            ("3.13.0pre1", "3.13.0rc1"),
            ("3.14.0a2", "3.14.0a2"),
            ("3.14.0alpha2", "3.14.0a2"),
            ("1.0b", "1.0b0"),
            ("1.0-1", "1.0.post1"),
            ("1.0.post", "1.0.post0"),
            ("1.0rev2", "1.0.post2"),
            ("1.0.dev3", "1.0.dev3"),
            ("1.0a1.post2.dev3", "1.0a1.post2.dev3"),
            ("1!2.0", "1!2.0"),
            ("3.14.0a1+", "3.14.0a1+"),
            ("1.0+Ubuntu-1", "1.0+ubuntu.1"),
        ];
        for (text, shown) in table {
            assert_eq!(v(text).to_string(), shown, "{text}");
        }
        for bad in [
            "", "3.", "a.b", "3.12.x", "3.12 4", "3.12-", "3.13t", "1.0+a/b",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn versions_order_as_pep_440_says() {
        let order = [
            "1.0.dev0",
            "1.0a1.dev1",
            "1.0a1",
            "1.0a2",
            "1.0b1",
            "1.0rc1",
            "1.0",
            "1.0+local",
            "1.0.post1.dev0",
            "1.0.post1",
            "1.0.1",
            "1.1",
            "1!0.1",
        ];
        for pair in order.windows(2) {
            assert!(v(pair[0]) < v(pair[1]), "{} < {}", pair[0], pair[1]);
        }
        assert_eq!(v("3.12").cmp(&v("3.12.0")), Ordering::Equal);
    }

    /// `requires-python` as projects write it, and the interpreters it
    /// admits.
    #[test]
    fn specifiers_as_a_table() {
        let table: &[(&str, &[&str], &[&str])] = &[
            (
                ">=3.10",
                &["3.10.0", "3.12.4", "4.0"],
                &["3.9.18", "2.7.18"],
            ),
            (
                ">=3.9,<3.13",
                &["3.9.0", "3.12.9"],
                &["3.13.0", "3.13.0rc1", "3.8.10"],
            ),
            (" >= 3.9 , < 3.13 ", &["3.11.2"], &["3.13.1"]),
            ("~=3.11", &["3.11.0", "3.12.4"], &["3.10.9", "4.0.0"]),
            ("~=3.11.2", &["3.11.2", "3.11.9"], &["3.11.1", "3.12.0"]),
            (
                "==3.12.*",
                &["3.12.0", "3.12.4", "3.12.0rc2"],
                &["3.11.9", "3.13.0"],
            ),
            ("==3.12", &["3.12.0", "3.12"], &["3.12.4"]),
            ("==3.12.4", &["3.12.4", "3.12.4+local"], &["3.12.5"]),
            ("!=3.12.*", &["3.11.9", "3.13.0"], &["3.12.4"]),
            (">=3.8,!=3.9.0", &["3.9.1", "3.8.0"], &["3.9.0", "3.7.17"]),
            ("<3.13", &["3.12.9"], &["3.13.0a1", "3.13.0"]),
            ("<3.13.0rc2", &["3.13.0rc1"], &["3.13.0rc2"]),
            (">3.12", &["3.12.1", "3.13.0"], &["3.12.0", "3.12.post1"]),
            ("<=3.12", &["3.12.0", "3.11.9"], &["3.12.1"]),
            ("===3.12.4", &["3.12.4"], &["3.12.4.0"]),
            // A pre-release that is installed passes (see the module).
            (">=3.13", &["3.14.0a2"], &["3.13.0rc1"]),
        ];
        for (text, yes, no) in table {
            let specs = Specifiers::parse(text).unwrap_or_else(|| panic!("{text}"));
            for version in *yes {
                assert!(specs.contains(&v(version)), "{text} admits {version}");
            }
            for version in *no {
                assert!(!specs.contains(&v(version)), "{text} refuses {version}");
            }
        }
        for bad in [
            "",
            "3.12",
            ">=",
            "~=3",
            ">=3.*",
            "==3.12.*.dev1",
            "^3.12",
            ">=3.10;",
        ] {
            assert_eq!(Specifiers::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_bare_version_is_every_release_it_starts() {
        let any_312 = Specifiers::prefix(&v("3.12"));
        assert!(any_312.contains(&v("3.12.4")) && !any_312.contains(&v("3.13.0")));
        let exact = Specifiers::prefix(&v("3.12.4"));
        assert!(exact.contains(&v("3.12.4")) && !exact.contains(&v("3.12.5")));
        let rc = Specifiers::prefix(&v("3.13.0rc1"));
        assert!(rc.contains(&v("3.13.0rc1")) && !rc.contains(&v("3.13.0")));
    }
}
