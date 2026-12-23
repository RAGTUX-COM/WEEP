//! A Python project's manifests read tolerantly, with char ranges: the
//! requirements of a `pyproject.toml` and of a `requirements.txt`, the
//! places that name an index other than PyPI's, the files a requirements
//! file includes, and what the caret is in for completion.
//!
//! `pyproject.toml` is read with `weep_crates::toml` (the line-tolerant
//! reader `Cargo.toml`'s help uses), so a half-typed string costs only
//! itself. The PEP 508 strings read are those of:
//!
//! - `[project]`'s `dependencies` and `optional-dependencies.<extra>`;
//! - `[dependency-groups]` (PEP 735; an `{include-group = ...}` is passed
//!   over);
//! - `[build-system]`'s `requires`;
//! - `[tool.uv]`'s `dev-dependencies`, `constraint-dependencies` and
//!   `override-dependencies`, PEP 508 lists like the others.
//!
//! **Poetry's own tables** (`[tool.poetry.dependencies]` and its groups)
//! are not read: their values are Poetry's constraint language (`^1.2`,
//! `~1.2`, `*`, tables with `version`), not PEP 440, and Poetry 2 reads
//! `[project]` as the others do. Poetry's and PDM's `source` tables are
//! read, as other indexes.
//!
//! In a requirements file: one requirement a line, a comment from a `#`
//! that starts the line or follows a space, a requirement's own options
//! (`--hash`) cut off; `-r`/`-c` includes kept as places only; `-i`,
//! `--index-url`, `--extra-index-url`, `-f`, `--find-links` and
//! `--no-index` kept as places that name another index; a URL, a path or
//! an `-e` line kept as a requirement that is no registry's (its name from
//! `#egg=` when it gives one). A line continued with `\` is not joined.

use crate::spec::{self, Requirement, Source};
use std::ops::Range;
use std::path::Path;
use weep_crates::toml::{self, Chars, Item, Pair, Value};

/// Which kind of manifest a text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pyproject,
    Requirements,
}

impl Kind {
    /// By the file's name: a `.txt` or `.in` (pip-tools') is a
    /// requirements file, anything else `pyproject.toml`.
    pub fn of_path(path: &Path) -> Kind {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if name.ends_with(".txt") || name.ends_with(".in") {
            Kind::Requirements
        } else {
            Kind::Pyproject
        }
    }

    /// For a text with no path: TOML when a line opens a table.
    pub fn guess(text: &str) -> Kind {
        if text.lines().any(|l| l.trim_start().starts_with('[')) {
            Kind::Pyproject
        } else {
            Kind::Requirements
        }
    }
}

/// The list a requirement is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Group {
    /// `[project].dependencies`.
    Project,
    /// `[project.optional-dependencies]`, by extra.
    Optional(String),
    /// `[dependency-groups]`, by group.
    DependencyGroup(String),
    /// `[build-system].requires`.
    BuildSystem,
    /// One of `[tool.uv]`'s lists, by key.
    Uv(String),
    /// A requirements file's lines.
    Requirements,
}

/// One requirement, its ranges char offsets into the manifest's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dependency {
    pub group: Group,
    /// Its name is empty for a URL or a path that names none.
    pub requirement: Requirement,
    /// The string with its quotes (`pyproject.toml`), or the
    /// requirement's text (a requirements file).
    pub literal: Range<usize>,
    /// The string is closed (always, in a requirements file).
    pub closed: bool,
}

/// A place in a manifest: an include, or a setting that names an index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// What it is, as written: `--index-url`, `-r`, `[[tool.uv.index]]`.
    pub what: String,
    /// Its value: a URL, a file, `true`; empty when none is written yet.
    pub value: String,
    pub range: Range<usize>,
}

/// What a manifest holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub kind: Kind,
    pub dependencies: Vec<Dependency>,
    /// Settings that choose indexes or turn the index off. PyPI's own
    /// address among them is told apart by the caller
    /// ([`crate::registry::is_pypi`]).
    pub indexes: Vec<Place>,
    /// The names `[tool.uv.sources]` gives a source of their own (git, a
    /// path, a URL, a named index, the workspace), PEP 503's way.
    pub own_sources: Vec<String>,
    /// `-r` and `-c` lines.
    pub includes: Vec<Place>,
    /// `[project].name`, PEP 503's way.
    pub name: Option<String>,
}

impl Manifest {
    pub fn parse(kind: Kind, text: &str) -> Manifest {
        match kind {
            Kind::Pyproject => pyproject(text),
            Kind::Requirements => requirements(text),
        }
    }
}

/// A requirement read from `content` (the text inside a string, or a
/// line's), placed at the char offset `base`.
fn placed(content: &str, base: usize) -> Option<Requirement> {
    let mut r = spec::parse(content)?;
    let shift = |r: &mut Range<usize>| *r = base + r.start..base + r.end;
    shift(&mut r.name_range);
    if let Some((_, range)) = r.specifier.as_mut() {
        shift(range);
    }
    Some(r)
}

/// The full key path of a pair under the table `table`.
fn path_of(table: &[String], pair: &Pair) -> Vec<String> {
    let mut path = table.to_vec();
    path.extend(pair.key.names());
    path
}

/// The list a key path holds requirements of.
fn group_of(path: &[String]) -> Option<Group> {
    let p: Vec<&str> = path.iter().map(String::as_str).collect();
    Some(match p.as_slice() {
        ["project", "dependencies"] => Group::Project,
        ["project", "optional-dependencies", extra] => Group::Optional(extra.to_string()),
        ["dependency-groups", group] => Group::DependencyGroup(group.to_string()),
        ["build-system", "requires"] => Group::BuildSystem,
        ["tool", "uv", key @ ("dev-dependencies" | "constraint-dependencies" | "override-dependencies")] => {
            Group::Uv(key.to_string())
        }
        _ => return None,
    })
}

/// The `url` of an inline table, or `""`.
fn url_in(pairs: &[Pair]) -> String {
    pairs
        .iter()
        .find(|p| p.key.names() == ["url"])
        .and_then(|p| p.value.as_ref()?.as_str().map(|s| s.value.clone()))
        .unwrap_or_default()
}

/// The index settings among TOML pairs and headers. `uv` is where uv's
/// settings sit: `["tool", "uv"]` in a `pyproject.toml`, `[]` in a
/// `uv.toml`.
pub(crate) struct TomlIndexes {
    pub places: Vec<Place>,
    pub own_sources: Vec<String>,
}

pub(crate) fn toml_indexes(text: &str, items: &[Item], uv: &[&str]) -> TomlIndexes {
    let chars = Chars::new(text);
    let mut out = TomlIndexes {
        places: Vec::new(),
        own_sources: Vec::new(),
    };
    let mut table: Vec<String> = Vec::new();
    // The `[[...]]` table whose `url` is still to come.
    let mut open: Option<usize> = None;
    let under = |path: &[String], prefix: &[&str]| -> Option<Vec<String>> {
        let n = prefix.len();
        (path.len() >= n && path[..n].iter().zip(prefix).all(|(a, b)| a == b))
            .then(|| path[n..].to_vec())
    };
    let pip: Vec<&str> = uv.iter().copied().chain(["pip"]).collect();
    for item in items {
        match item {
            Item::Header { key, array, range } => {
                table = key.names();
                open = None;
                let uv_index = under(&table, uv).as_deref() == Some(&["index".to_string()][..]);
                let source = *array
                    && (table == ["tool", "poetry", "source"]
                        || table == ["tool", "pdm", "source"]);
                let named = (uv_index || source).then(|| format!("[[{}]]", table.join(".")));
                if let Some(what) = named {
                    open = Some(out.places.len());
                    out.places.push(Place {
                        what,
                        value: String::new(),
                        range: chars.range(range),
                    });
                }
            }
            Item::Pair(pair) => {
                let path = path_of(&table, pair);
                let Some(value) = &pair.value else { continue };
                let range = chars.range(&pair.range);
                if let Some(ix) = open {
                    if pair.key.names() == ["url"] {
                        if let Some(s) = value.as_str() {
                            out.places[ix].value = s.value.clone();
                        }
                    }
                    continue;
                }
                let rest = under(&path, uv).or_else(|| under(&path, &pip));
                let Some(rest) = rest else { continue };
                let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
                match rest.as_slice() {
                    [key @ ("index-url" | "default-index")] => {
                        if let Some(s) = value.as_str() {
                            out.places.push(Place {
                                what: key.to_string(),
                                value: s.value.clone(),
                                range,
                            });
                        }
                    }
                    [key @ ("extra-index-url" | "find-links")] => {
                        if let Value::Array { items, .. } = value {
                            for v in items.iter().filter_map(Value::as_str) {
                                out.places.push(Place {
                                    what: key.to_string(),
                                    value: v.value.clone(),
                                    range: chars.range(&v.range),
                                });
                            }
                        }
                    }
                    ["no-index"] if value.as_bool() == Some(true) => out.places.push(Place {
                        what: "no-index".into(),
                        value: "true".into(),
                        range,
                    }),
                    ["index"] => {
                        if let Value::Array { items, .. } = value {
                            for v in items {
                                let url = match v {
                                    Value::Table { pairs, .. } => url_in(pairs),
                                    _ => String::new(),
                                };
                                out.places.push(Place {
                                    what: "index".into(),
                                    value: url,
                                    range: chars.range(&v.range()),
                                });
                            }
                        }
                    }
                    ["sources", name] => out.own_sources.push(spec::normalize(name)),
                    ["sources"] => {
                        if let Value::Table { pairs, .. } = value {
                            for p in pairs {
                                if let Some(name) = p.key.names().first() {
                                    out.own_sources.push(spec::normalize(name));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    out
}

fn pyproject(text: &str) -> Manifest {
    let items = toml::parse(text);
    let chars = Chars::new(text);
    let mut out = Manifest {
        kind: Kind::Pyproject,
        dependencies: Vec::new(),
        indexes: Vec::new(),
        own_sources: Vec::new(),
        includes: Vec::new(),
        name: None,
    };
    let mut table: Vec<String> = Vec::new();
    for item in &items {
        let pair = match item {
            Item::Header { key, .. } => {
                table = key.names();
                continue;
            }
            Item::Pair(pair) => pair,
        };
        let path = path_of(&table, pair);
        if path == ["project", "name"] {
            out.name = pair
                .value
                .as_ref()
                .and_then(Value::as_str)
                .map(|s| spec::normalize(&s.value));
        }
        let Some(group) = group_of(&path) else {
            continue;
        };
        let Some(Value::Array { items, .. }) = &pair.value else {
            continue;
        };
        for s in items.iter().filter_map(Value::as_str) {
            // Read from the string's text, not its value, so that the
            // ranges hold: an escape (`\"` in a marker) is left as written,
            // and names and specifiers have none. The marker, which has
            // no range, is the value's: decoded, so `python_version <
            // \"3.11\"` is told against the interpreter as it means.
            let Some(raw) = text.get(s.content.clone()) else {
                continue;
            };
            let content = chars.range(&s.content);
            if let Some(mut requirement) = placed(raw, content.start) {
                if requirement.marker.is_some() {
                    requirement.marker = spec::parse(&s.value).and_then(|r| r.marker);
                }
                out.dependencies.push(Dependency {
                    group: group.clone(),
                    requirement,
                    literal: chars.range(&s.range),
                    closed: s.closed,
                });
            }
        }
    }
    let found = toml_indexes(text, &items, &["tool", "uv"]);
    out.indexes = found.places;
    out.own_sources = found.own_sources;
    out
}

/// A requirements line's text without its comment.
fn uncommented(line: &str) -> &str {
    let mut prev_space = true;
    for (i, c) in line.char_indices() {
        if c == '#' && prev_space {
            return &line[..i];
        }
        prev_space = c.is_whitespace();
    }
    line
}

/// The option of a line that starts with `-`: its name and value (`-r
/// x`, `-rx`, `--requirement=x`, `--requirement x`), and the byte offset
/// of the value in the line.
fn option(line: &str) -> (&str, &str) {
    let t = line.trim();
    let end = t
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(t.len());
    let (name, rest) = t.split_at(end);
    if !name.starts_with("--") && name.len() > 2 {
        return (&name[..2], name[2..].trim());
    }
    let value = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '=');
    (name, value.trim())
}

/// The name a URL's `#egg=` fragment gives.
fn egg(url: &str) -> Option<String> {
    let frag = url.split_once('#')?.1;
    let egg = frag
        .split('&')
        .find_map(|kv| kv.strip_prefix("egg="))?
        .split(['[', '<', '>', '=', '!', '~', ';'])
        .next()?;
    spec::valid_name(egg).then(|| egg.to_string())
}

/// A requirement that is a bare URL or path.
fn elsewhere(target: &str, base: usize) -> Requirement {
    let source = if spec::is_url(target) {
        Source::Url(target.to_string())
    } else {
        Source::Path(target.to_string())
    };
    Requirement {
        name: egg(target).unwrap_or_default(),
        name_range: base..base,
        extras: Vec::new(),
        specifier: None,
        source,
        marker: None,
    }
}

/// Whether `text` starts with a name followed by what a PEP 508
/// requirement may have after its name (and not `:` or `/`, as a URL or a
/// path does).
fn starts_as_requirement(text: &str) -> bool {
    let name = text
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        .count();
    if name == 0 {
        return false;
    }
    let next = text[name..].trim_start().chars().next();
    next.is_none_or(|c| "[(;@<>=!~,".contains(c)) && !text[name..].starts_with(['/', '\\', ':'])
}

/// Cuts a requirement's own options (`--hash=...`) off its line.
fn without_options(line: &str) -> &str {
    let mut prev_space = false;
    for (i, c) in line.char_indices() {
        if prev_space && line[i..].starts_with("--") {
            return &line[..i];
        }
        prev_space = c.is_whitespace();
    }
    line
}

/// Byte offset to char offset in `s`.
fn chars_to(s: &str, byte: usize) -> usize {
    s[..byte].chars().count()
}

/// Each line of a text with the char offset it starts at.
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    text.split_inclusive('\n').map(move |raw| {
        let start = at;
        at += raw.chars().count();
        (start, raw.trim_end_matches(['\n', '\r']))
    })
}

fn requirements(text: &str) -> Manifest {
    let mut out = Manifest {
        kind: Kind::Requirements,
        dependencies: Vec::new(),
        indexes: Vec::new(),
        own_sources: Vec::new(),
        includes: Vec::new(),
        name: None,
    };
    for (start, line) in lines(text) {
        let body = uncommented(line);
        let lead = body.len() - body.trim_start().len();
        let t = body.trim();
        if t.is_empty() {
            continue;
        }
        let base = start + chars_to(line, lead);
        let range = base..base + t.chars().count();
        if t.starts_with('-') {
            let (name, value) = option(t);
            let place = Place {
                what: name.to_string(),
                value: value.to_string(),
                range: range.clone(),
            };
            match name {
                "-r" | "--requirement" | "-c" | "--constraint" => out.includes.push(place),
                "-i" | "--index-url" | "--extra-index-url" | "-f" | "--find-links"
                | "--no-index" => out.indexes.push(place),
                "-e" | "--editable" if !value.is_empty() => {
                    let at = base + chars_to(t, t.len() - value.len());
                    // pip takes a path or a URL here, never a registry's name.
                    let requirement = elsewhere(value, at);
                    out.dependencies.push(Dependency {
                        group: Group::Requirements,
                        requirement,
                        literal: range,
                        closed: true,
                    });
                }
                _ => {}
            }
            continue;
        }
        let req = without_options(t).trim_end();
        let literal = base..base + req.chars().count();
        let requirement = if starts_as_requirement(req) {
            placed(req, base)
        } else {
            Some(elsewhere(req, base))
        };
        if let Some(requirement) = requirement {
            out.dependencies.push(Dependency {
                group: Group::Requirements,
                requirement,
                literal,
                closed: true,
            });
        }
    }
    out
}

/// What the caret is in, for completion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Context {
    /// A requirement's name: what is typed of it before the caret, and
    /// the range the whole name covers.
    Name {
        group: Group,
        prefix: String,
        replace: Range<usize>,
    },
    /// A version after a specifier's operator.
    Version {
        name: String,
        op: String,
        prefix: String,
        replace: Range<usize>,
    },
}

const OPS: [&str; 8] = ["===", "~=", "==", "!=", "<=", ">=", "<", ">"];

fn name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')
}

fn version_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'*' | b'+' | b'!' | b'-' | b'_')
}

/// The context in one requirement's text `content` (at char `base`),
/// the caret at the char `caret` of it.
fn requirement_context(group: Group, content: &str, base: usize, caret: usize) -> Option<Context> {
    let at = content
        .char_indices()
        .nth(caret)
        .map_or(content.len(), |(i, _)| i);
    let before = &content[..at];
    let lead = before.len() - before.trim_start().len();
    let name_len = before[lead..].bytes().take_while(|b| name_byte(*b)).count();
    let name_end = lead + name_len;
    if name_end == before.len() {
        // The whole name, the chars after the caret too.
        let full = content[lead..]
            .bytes()
            .take_while(|b| name_byte(*b))
            .count();
        if before[lead..].starts_with(['.', '/', '~']) {
            return None;
        }
        return Some(Context::Name {
            group,
            prefix: before[lead..].to_string(),
            replace: base + chars_to(content, lead)..base + chars_to(content, lead + full),
        });
    }
    if name_len == 0 {
        return None;
    }
    let name = before[lead..name_end].to_string();
    let mut rest = &before[name_end..];
    if rest.contains(['@', ';']) {
        return None;
    }
    let trimmed = rest.trim_start();
    if let Some(extras) = trimmed.strip_prefix('[') {
        let close = extras.find(']')?;
        rest = &extras[close + 1..];
    }
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('(').unwrap_or(rest);
    let clause = rest.rsplit(',').next().unwrap_or(rest).trim_start();
    let op = OPS.iter().find(|op| clause.starts_with(**op))?;
    let typed = clause[op.len()..].trim_start();
    if !typed.bytes().all(version_byte) {
        return None;
    }
    let from = before.len() - typed.len();
    let end = at
        + content[at..]
            .bytes()
            .take_while(|b| version_byte(*b))
            .count();
    Some(Context::Version {
        name,
        op: op.to_string(),
        prefix: typed.to_string(),
        replace: base + chars_to(content, from)..base + chars_to(content, end),
    })
}

/// What the caret (a char offset) is in.
pub fn context(kind: Kind, text: &str, caret: usize) -> Option<Context> {
    match kind {
        Kind::Pyproject => {
            let chars = Chars::new(text);
            let byte = chars.byte(caret);
            let mut table: Vec<String> = Vec::new();
            for item in toml::parse(text) {
                let pair = match item {
                    Item::Header { key, .. } => {
                        table = key.names();
                        continue;
                    }
                    Item::Pair(pair) => pair,
                };
                let path = path_of(&table, &pair);
                let Some(group) = group_of(&path) else {
                    continue;
                };
                let Some(Value::Array { items, .. }) = &pair.value else {
                    continue;
                };
                let hit = items
                    .iter()
                    .filter_map(Value::as_str)
                    .find(|s| s.content.start <= byte && byte <= s.content.end);
                if let Some(s) = hit {
                    let raw = &text[s.content.clone()];
                    let base = chars.char(s.content.start);
                    return requirement_context(group, raw, base, caret - base);
                }
            }
            None
        }
        Kind::Requirements => {
            let (start, line) = lines(text)
                .take_while(|(start, _)| *start <= caret)
                .last()
                .unwrap_or((0, ""));
            let offset = caret - start;
            if offset > line.chars().count() {
                return None;
            }
            let body = uncommented(line);
            if offset > body.chars().count() || body.trim_start().starts_with('-') {
                return None;
            }
            let lead = body.len() - body.trim_start().len();
            let cut = without_options(&body[lead..]);
            let base = start + chars_to(line, lead);
            if caret < base || caret - base > cut.chars().count() {
                return None;
            }
            requirement_context(Group::Requirements, cut, base, caret - base)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str, r: &Range<usize>) -> String {
        text.chars().skip(r.start).take(r.len()).collect()
    }

    const PYPROJECT: &str = r#"[build-system]
requires = ["hatchling>=1.20"]

[project]
name = "My_App"
dependencies = [
    "requests>=2.28",
    "Flask[async] ~= 3.0",   # a comment
    "pip @ https://example.com/pip.zip",
    "ünïcode-free; python_version < '3.9'",
    "tomli>=1.1.0 ; python_version < \"3.11\"",
]

[project.optional-dependencies]
test = ["pytest>=8", "coverage[toml]"]

[dependency-groups]
dev = ["ruff==0.15.14", {include-group = "test"}]

[tool.uv]
dev-dependencies = ["mypy"]

[tool.uv.sources]
mine = { path = "../mine" }

[[tool.uv.index]]
name = "corp"
url = "https://corp.example/simple"

[tool.poetry.dependencies]
python = "^3.12"
"#;

    #[test]
    fn pyproject_lists_each_requirement_with_its_ranges() {
        let m = Manifest::parse(Kind::Pyproject, PYPROJECT);
        let rows: Vec<(Group, String, Option<String>)> = m
            .dependencies
            .iter()
            .map(|d| {
                (
                    d.group.clone(),
                    cut(PYPROJECT, &d.requirement.name_range),
                    d.requirement
                        .specifier
                        .as_ref()
                        .map(|(_, r)| cut(PYPROJECT, r)),
                )
            })
            .collect();
        let s = |x: &str| Some(x.to_string());
        assert_eq!(
            rows,
            [
                (Group::BuildSystem, "hatchling".into(), s(">=1.20")),
                (Group::Project, "requests".into(), s(">=2.28")),
                (Group::Project, "Flask".into(), s("~= 3.0")),
                (Group::Project, "pip".into(), None),
                (Group::Project, "tomli".into(), s(">=1.1.0")),
                (Group::Optional("test".into()), "pytest".into(), s(">=8")),
                (Group::Optional("test".into()), "coverage".into(), None),
                (
                    Group::DependencyGroup("dev".into()),
                    "ruff".into(),
                    s("==0.15.14")
                ),
                (Group::Uv("dev-dependencies".into()), "mypy".into(), None),
            ]
        );
        let requests = &m.dependencies[1];
        assert_eq!(cut(PYPROJECT, &requests.literal), "\"requests>=2.28\"");
        assert!(matches!(
            m.dependencies[3].requirement.source,
            Source::Url(_)
        ));
        assert_eq!(m.name.as_deref(), Some("my-app"));
        assert_eq!(m.own_sources, ["mine"]);
        let indexes: Vec<(&str, &str)> = m
            .indexes
            .iter()
            .map(|p| (p.what.as_str(), p.value.as_str()))
            .collect();
        assert_eq!(
            indexes,
            [("[[tool.uv.index]]", "https://corp.example/simple")]
        );
    }

    #[test]
    fn a_half_typed_pyproject_keeps_the_rest() {
        let text = "[project]\ndependencies = [\n  \"requests>=2\",\n  \"numpy>=\n  \"rich\",\n]\n[tool.uv]\nindex-url = \"https://pypi.org/simple\"\nextra-index-url = [\"https://x/simple\"]\n";
        let m = Manifest::parse(Kind::Pyproject, text);
        let names: Vec<(&str, bool)> = m
            .dependencies
            .iter()
            .map(|d| (d.requirement.name.as_str(), d.closed))
            .collect();
        assert_eq!(
            names,
            [("requests", true), ("numpy", false), ("rich", true)]
        );
        let values: Vec<&str> = m.indexes.iter().map(|p| p.value.as_str()).collect();
        assert_eq!(values, ["https://pypi.org/simple", "https://x/simple"]);
    }

    const REQUIREMENTS: &str = "# pinned\r\n-r base.txt\r\n--constraint=constraints.txt\r\n--index-url https://corp/simple\r\n-i https://pypi.org/simple\r\nrequests==2.31.0 --hash=sha256:abc  # web\r\nDjango>=4.2,<5 ; python_version >= \"3.10\"\r\n./local/pkg\r\n-e git+https://github.com/a/b.git#egg=bee\r\nhttps://x.example/a-1.0.tar.gz\r\nnumpy\r\n";

    #[test]
    fn requirements_lines_options_and_places() {
        let m = Manifest::parse(Kind::Requirements, REQUIREMENTS);
        let rows: Vec<(String, String, String)> = m
            .dependencies
            .iter()
            .map(|d| {
                let source = match &d.requirement.source {
                    Source::Registry => "registry".to_string(),
                    Source::Url(u) => format!("url {u}"),
                    Source::Path(p) => format!("path {p}"),
                };
                (
                    d.requirement.name.clone(),
                    cut(REQUIREMENTS, &d.literal),
                    source,
                )
            })
            .collect();
        let row = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        assert_eq!(
            rows,
            [
                row("requests", "requests==2.31.0", "registry"),
                row(
                    "Django",
                    "Django>=4.2,<5 ; python_version >= \"3.10\"",
                    "registry"
                ),
                row("", "./local/pkg", "path ./local/pkg"),
                row(
                    "bee",
                    "-e git+https://github.com/a/b.git#egg=bee",
                    "url git+https://github.com/a/b.git#egg=bee"
                ),
                row(
                    "",
                    "https://x.example/a-1.0.tar.gz",
                    "url https://x.example/a-1.0.tar.gz"
                ),
                row("numpy", "numpy", "registry"),
            ]
        );
        let django = &m.dependencies[1].requirement;
        assert_eq!(
            cut(REQUIREMENTS, &django.specifier.as_ref().unwrap().1),
            ">=4.2,<5"
        );
        let includes: Vec<(&str, &str)> = m
            .includes
            .iter()
            .map(|p| (p.what.as_str(), p.value.as_str()))
            .collect();
        assert_eq!(
            includes,
            [("-r", "base.txt"), ("--constraint", "constraints.txt")]
        );
        let indexes: Vec<(&str, &str)> = m
            .indexes
            .iter()
            .map(|p| (p.what.as_str(), p.value.as_str()))
            .collect();
        assert_eq!(
            indexes,
            [
                ("--index-url", "https://corp/simple"),
                ("-i", "https://pypi.org/simple")
            ]
        );
    }

    fn at(text: &str) -> (String, usize) {
        let caret = text.find('|').unwrap();
        let clean = text.replace('|', "");
        (clean, text[..caret].chars().count())
    }

    #[test]
    fn the_caret_in_a_name_or_a_version() {
        let (text, caret) = at("[project]\ndependencies = [\"req|uests>=2\", \"x\"]\n");
        let Some(Context::Name {
            prefix, replace, ..
        }) = context(Kind::Pyproject, &text, caret)
        else {
            panic!()
        };
        assert_eq!(
            (prefix.as_str(), cut(&text, &replace).as_str()),
            ("req", "requests")
        );

        let (text, caret) = at("[project]\ndependencies = [\"rich\", \"numpy >= 1.2|\n");
        let Some(Context::Version {
            name,
            op,
            prefix,
            replace,
        }) = context(Kind::Pyproject, &text, caret)
        else {
            panic!()
        };
        assert_eq!(
            (name.as_str(), op.as_str(), prefix.as_str()),
            ("numpy", ">=", "1.2")
        );
        assert_eq!(cut(&text, &replace), "1.2");

        let (text, caret) = at("[dependency-groups]\ndev = [\"pytest[cov]>=8,<|\"]\n");
        assert!(matches!(
            context(Kind::Pyproject, &text, caret),
            Some(Context::Version { ref op, .. }) if op == "<"
        ));
        // Outside a list of requirements, in a marker, in a URL: nothing.
        for text in [
            "[project]\nname = \"fl|\"\n",
            "[project]\ndependencies = [\"x; python_version > '3|'\"]\n",
            "[project]\ndependencies = [\"x @ https://|\"]\n",
            "[tool.poetry.dependencies]\nflask = \"^|\"\n",
        ] {
            let (text, caret) = at(text);
            assert_eq!(context(Kind::Pyproject, &text, caret), None, "{text}");
        }

        let (text, caret) = at("requests\nfla|sk==3\n# dj|\n");
        let Some(Context::Name {
            prefix, replace, ..
        }) = context(Kind::Requirements, &text, caret)
        else {
            panic!()
        };
        assert_eq!(
            (prefix.as_str(), cut(&text, &replace).as_str()),
            ("fla", "flask")
        );
        let (text, caret) = at("requests\nflask==3.|  # web\n");
        assert!(matches!(
            context(Kind::Requirements, &text, caret),
            Some(Context::Version { ref prefix, .. }) if prefix == "3."
        ));
        for text in ["# dj|\n", "-r ba|\n", "x==1 # y|\n", "./lo|\n"] {
            let (text, caret) = at(text);
            assert_eq!(context(Kind::Requirements, &text, caret), None, "{text}");
        }
    }

    #[test]
    fn kinds_by_name_and_by_text() {
        assert_eq!(
            Kind::of_path(Path::new("/w/requirements-dev.txt")),
            Kind::Requirements
        );
        assert_eq!(
            Kind::of_path(Path::new("/w/requirements.in")),
            Kind::Requirements
        );
        assert_eq!(
            Kind::of_path(Path::new("/w/pyproject.toml")),
            Kind::Pyproject
        );
        assert_eq!(Kind::guess("[project]\n"), Kind::Pyproject);
        assert_eq!(Kind::guess("requests\n"), Kind::Requirements);
    }

    /// A marker written with TOML's escaped quotes in a basic string is
    /// read as its value says (`"3.11"`), the name's and specifier's
    /// ranges still on the text.
    #[test]
    fn a_markers_escaped_quotes_are_its_values() {
        let text = "[project]\ndependencies = [\n    \"tomli>=2.0; python_version < \\\"3.11\\\"\",\n    'attrs ; sys_platform == \"win32\"',\n]\n";
        let m = Manifest::parse(Kind::Pyproject, text);
        let markers: Vec<Option<&str>> = m
            .dependencies
            .iter()
            .map(|d| d.requirement.marker.as_deref())
            .collect();
        assert_eq!(
            markers,
            [
                Some("python_version < \"3.11\""),
                Some("sys_platform == \"win32\"")
            ]
        );
        let tomli = &m.dependencies[0].requirement;
        let chars: Vec<char> = text.chars().collect();
        let name: String = chars[tomli.name_range.clone()].iter().collect();
        assert_eq!(name, "tomli");
    }
}
