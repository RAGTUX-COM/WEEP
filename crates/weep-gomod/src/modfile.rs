//! WEEP's own reader of the `go.mod` and `go.work` syntax (the Go pack's
//! rung 5), tolerant of half-typed text: every directive with the char
//! ranges of its words, so that the build tool's tool reads a module from
//! its file alone (no `go mod edit -json`, which is a process) and the
//! manifest help knows where a requirement's path and version are.
//!
//! The syntax, as the `go` command's `modfile` package reads it: a line is
//! a verb and its arguments; `verb (` opens a block whose lines are each
//! one entry of the verb, `)` closes it; `//` starts a comment; an argument
//! is a run of chars other than blanks, quotes and parentheses, a
//! double-quoted string (Go's escapes) or a back-quoted one; `=>` stands
//! alone. A requirement whose line comment is `indirect` is indirect.
//! Checked against `go mod edit -json` and `go work edit -json` on the
//! same files (`tests::the_go_commands_own_reading_agrees`).

use std::ops::Range;

/// A word of a line: its text (a string's unquoted) and its chars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    pub range: Range<usize>,
}

/// One entry: its verb (the block's, inside one), its words, its comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub verb: String,
    pub args: Vec<Word>,
    /// The text after `//` on the entry's line, trimmed.
    pub comment: Option<String>,
    /// The 0-based line.
    pub line: usize,
    /// Whether it sits in a `verb (` … `)` block.
    pub in_block: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Word(Word),
    Open,
    Close,
    Comment(String),
}

/// The tokens of one line (`chars` the whole text, `start..end` the line).
fn tokens(chars: &[char], start: usize, end: usize) -> Vec<Token> {
    let mut out = Vec::new();
    let mut i = start;
    while i < end {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            let text: String = chars[i + 2..end].iter().collect();
            out.push(Token::Comment(text.trim().to_string()));
            break;
        } else if c == '(' {
            out.push(Token::Open);
            i += 1;
        } else if c == ')' {
            out.push(Token::Close);
            i += 1;
        } else if c == '=' && chars.get(i + 1) == Some(&'>') {
            out.push(Token::Word(Word {
                text: "=>".into(),
                range: i..i + 2,
            }));
            i += 2;
        } else if c == '"' || c == '`' {
            let from = i;
            let mut text = String::new();
            i += 1;
            while i < end && chars[i] != c {
                if c == '"' && chars[i] == '\\' && i + 1 < end {
                    i += 1;
                }
                text.push(chars[i]);
                i += 1;
            }
            // An unclosed string runs to the line's end.
            i = (i + 1).min(end);
            out.push(Token::Word(Word {
                text,
                range: from..i,
            }));
        } else {
            let from = i;
            while i < end {
                let d = chars[i];
                if d.is_whitespace()
                    || d == '"'
                    || d == '`'
                    || d == '('
                    || d == ')'
                    || (d == '/' && chars.get(i + 1) == Some(&'/'))
                    || (d == '=' && chars.get(i + 1) == Some(&'>'))
                {
                    break;
                }
                i += 1;
            }
            out.push(Token::Word(Word {
                text: chars[from..i].iter().collect(),
                range: from..i,
            }));
        }
    }
    out
}

/// Every entry of a `go.mod` or `go.work` text, in order.
pub fn entries(text: &str) -> Vec<Entry> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut block: Option<String> = None;
    let (mut start, mut line) = (0usize, 0usize);
    while start <= chars.len() {
        let end = chars[start..]
            .iter()
            .position(|c| *c == '\n')
            .map_or(chars.len(), |p| start + p);
        let mut toks = tokens(&chars, start, end);
        let comment = match toks.last() {
            Some(Token::Comment(c)) => {
                let c = c.clone();
                toks.pop();
                Some(c)
            }
            _ => None,
        };
        match (&block, toks.as_slice()) {
            (Some(_), [Token::Close, ..]) => block = None,
            (Some(verb), _) => {
                let args: Vec<Word> = toks
                    .into_iter()
                    .filter_map(|t| match t {
                        Token::Word(w) => Some(w),
                        _ => None,
                    })
                    .collect();
                if !args.is_empty() {
                    out.push(Entry {
                        verb: verb.clone(),
                        args,
                        comment,
                        line,
                        in_block: true,
                    });
                }
            }
            (None, [Token::Word(verb), Token::Open]) => block = Some(verb.text.clone()),
            (None, [Token::Word(verb), rest @ ..]) => {
                let args = rest
                    .iter()
                    .filter_map(|t| match t {
                        Token::Word(w) => Some(w.clone()),
                        _ => None,
                    })
                    .collect();
                out.push(Entry {
                    verb: verb.text.clone(),
                    args,
                    comment,
                    line,
                    in_block: false,
                });
            }
            _ => {}
        }
        start = end + 1;
        line += 1;
    }
    out
}

/// A module path with a version, where a directive names one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub path: Word,
    pub version: Option<Word>,
}

/// A `require` line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Require {
    pub path: Word,
    pub version: Option<Word>,
    /// Its comment says `indirect` (as its first word, `// indirect; …`).
    pub indirect: bool,
    pub line: usize,
}

/// A `replace` line: `old [v] => new [v]`; a `new` without a version is
/// a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replace {
    pub old: Version,
    pub new: Version,
    pub line: usize,
}

impl Replace {
    /// Whether it replaces with a folder (no version, as the `go` command
    /// reads one: a path starting `./`, `../` or `/`, or with no version).
    pub fn is_folder(&self) -> bool {
        self.new.version.is_none()
    }
}

/// A `retract` line: one version or an interval `[lo, hi]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retract {
    pub low: String,
    pub high: String,
    /// Its rationale (the comment).
    pub rationale: Option<String>,
    pub line: usize,
}

/// A `go.mod` or `go.work` as read: each directive WEEP shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModFile {
    /// `module` (a `go.mod`'s).
    pub module: Option<Word>,
    /// Its `// Deprecated: …` comment.
    pub deprecated: Option<String>,
    pub go: Option<Word>,
    pub toolchain: Option<Word>,
    pub requires: Vec<Require>,
    pub replaces: Vec<Replace>,
    pub excludes: Vec<Version>,
    pub retracts: Vec<Retract>,
    /// `tool` lines (Go 1.24): the packages `go tool` runs.
    pub tools: Vec<Word>,
    /// `use` lines (a `go.work`'s): the member modules' folders.
    pub uses: Vec<Word>,
    /// `godebug` settings, `key=value`.
    pub godebug: Vec<Word>,
}

/// A module's deprecation, as the `go` command reads it: the comment
/// lines right above the `module` line and its own comment, each trimmed
/// and joined by line breaks; the paragraph (lines between empty ones)
/// that starts with `Deprecated:`, without it.
pub fn deprecation(text: &str, line: usize, suffix: Option<&str>) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut before = Vec::new();
    for l in lines[..line.min(lines.len())].iter().rev() {
        match l.trim().strip_prefix("//") {
            Some(c) => before.push(c.trim()),
            None => break,
        }
    }
    before.reverse();
    before.extend(suffix);
    let joined = before.join("\n");
    joined
        .split("\n\n")
        .find_map(|p| p.strip_prefix("Deprecated:"))
        .map(|d| d.trim_start_matches(' ').to_string())
}

fn path_version(args: &[Word]) -> Option<Version> {
    let path = args.first()?.clone();
    Some(Version {
        path,
        version: args.get(1).cloned(),
    })
}

impl ModFile {
    pub fn parse(text: &str) -> ModFile {
        let mut out = ModFile::default();
        for e in entries(text) {
            let a = &e.args;
            match e.verb.as_str() {
                "module" => {
                    out.module = a.first().cloned();
                    out.deprecated = deprecation(text, e.line, e.comment.as_deref());
                }
                "go" => out.go = a.first().cloned(),
                "toolchain" => out.toolchain = a.first().cloned(),
                "require" => {
                    if let Some(path) = a.first() {
                        let indirect = e
                            .comment
                            .as_deref()
                            .is_some_and(|c| c == "indirect" || c.starts_with("indirect;"));
                        out.requires.push(Require {
                            path: path.clone(),
                            version: a.get(1).cloned(),
                            indirect,
                            line: e.line,
                        });
                    }
                }
                "replace" => {
                    let arrow = a.iter().position(|w| w.text == "=>");
                    if let Some(arrow) = arrow {
                        if let (Some(old), Some(new)) =
                            (path_version(&a[..arrow]), path_version(&a[arrow + 1..]))
                        {
                            out.replaces.push(Replace {
                                old,
                                new,
                                line: e.line,
                            });
                        }
                    }
                }
                "exclude" => out.excludes.extend(path_version(a)),
                "retract" => {
                    let words: Vec<&str> = a.iter().map(|w| w.text.as_str()).collect();
                    let (low, high) = match words.as_slice() {
                        [one] if !one.starts_with('[') => (one.to_string(), one.to_string()),
                        // `[v1.0.0, v1.1.0]` read as words `[v1.0.0,` `v1.1.0]`.
                        many => {
                            let joined = many.concat();
                            let inner = joined.trim_start_matches('[').trim_end_matches(']');
                            match inner.split_once(',') {
                                Some((lo, hi)) => (lo.trim().to_string(), hi.trim().to_string()),
                                None => continue,
                            }
                        }
                    };
                    out.retracts.push(Retract {
                        low,
                        high,
                        rationale: e.comment.clone(),
                        line: e.line,
                    });
                }
                "tool" => out.tools.extend(a.first().cloned()),
                "use" => out.uses.extend(a.first().cloned()),
                "godebug" => out.godebug.extend(a.iter().cloned()),
                _ => {}
            }
        }
        out
    }

    /// The replacement of `path` at `version`: a line naming that version,
    /// else one naming none.
    pub fn replacement(&self, path: &str, version: Option<&str>) -> Option<&Replace> {
        let of = |r: &&Replace| r.old.path.text == path;
        self.replaces
            .iter()
            .filter(of)
            .find(|r| {
                r.old.version.as_ref().map(|v| v.text.as_str()) == version && version.is_some()
            })
            .or_else(|| {
                self.replaces
                    .iter()
                    .filter(of)
                    .find(|r| r.old.version.is_none())
            })
    }

    /// Whether `version` of `path` is excluded.
    pub fn excluded(&self, path: &str, version: &str) -> bool {
        self.excludes
            .iter()
            .any(|x| x.path.text == path && x.version.as_ref().is_some_and(|v| v.text == version))
    }
}

#[cfg(test)]
mod tests;
