//! Gradle's build and settings scripts as tokens, Groovy's and Kotlin's
//! alike (nothing is evaluated): words, string literals with the chars of
//! their contents, and single punctuation marks; comments skipped. A
//! half-typed script still reads: an unclosed string ends at its line's
//! end (a triple-quoted one at the text's).

use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A word: an identifier, a keyword, a number.
    Word,
    /// A string literal (`'…'`, `"…"`, triple-quoted, a Kotlin backtick
    /// name); `text` is its contents as written.
    Str,
    /// One mark: `{`, `}`, `(`, `)`, `=`, `,`, `:`, `.` and the rest.
    Punct,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: Kind,
    pub text: String,
    /// A string's contents' chars (quotes left out), another token's own.
    pub range: Range<usize>,
    /// The quote a string was written with (`'`, `"`, `` ` ``).
    pub quote: char,
    /// The line it starts on, 0-based.
    pub line: usize,
}

impl Token {
    pub fn is(&self, kind: Kind, text: &str) -> bool {
        self.kind == kind && self.text == text
    }

    pub fn is_word(&self, text: &str) -> bool {
        self.is(Kind::Word, text)
    }

    pub fn is_punct(&self, text: &str) -> bool {
        self.is(Kind::Punct, text)
    }

    /// A string with no `$` in it: a value written out.
    pub fn is_plain_str(&self) -> bool {
        self.kind == Kind::Str && self.quote != '`' && !self.text.contains('$')
    }
}

/// The tokens of a script.
pub fn tokens(text: &str) -> Vec<Token> {
    let s: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut line = 0;
    while i < s.len() {
        let c = s[i];
        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '/' && s.get(i + 1) == Some(&'/') {
            while i < s.len() && s[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && s.get(i + 1) == Some(&'*') {
            i += 2;
            while i < s.len() && !(s[i] == '*' && s.get(i + 1) == Some(&'/')) {
                if s[i] == '\n' {
                    line += 1;
                }
                i += 1;
            }
            i = (i + 2).min(s.len());
            continue;
        }
        if c == '\'' || c == '"' || c == '`' {
            let triple = c != '`' && s.get(i + 1) == Some(&c) && s.get(i + 2) == Some(&c);
            let open = if triple { 3 } else { 1 };
            let start = i + open;
            let mut j = start;
            let start_line = line;
            loop {
                if j >= s.len() {
                    break;
                }
                if triple {
                    if s[j] == c && s.get(j + 1) == Some(&c) && s.get(j + 2) == Some(&c) {
                        break;
                    }
                } else if s[j] == c || s[j] == '\n' {
                    break;
                } else if s[j] == '\\' {
                    j += 1;
                }
                if j < s.len() && s[j] == '\n' {
                    line += 1;
                }
                j += 1;
            }
            let end = j.min(s.len());
            out.push(Token {
                kind: Kind::Str,
                text: s[start.min(end)..end].iter().collect(),
                range: start.min(end)..end,
                quote: c,
                line: start_line,
            });
            i = if end < s.len() && s[end] == c {
                end + open
            } else {
                end
            };
            continue;
        }
        if c.is_alphanumeric() || c == '_' {
            let start = i;
            while i < s.len() && (s[i].is_alphanumeric() || s[i] == '_') {
                i += 1;
            }
            out.push(Token {
                kind: Kind::Word,
                text: s[start..i].iter().collect(),
                range: start..i,
                quote: ' ',
                line,
            });
            continue;
        }
        out.push(Token {
            kind: Kind::Punct,
            text: c.to_string(),
            range: i..i + 1,
            quote: ' ',
            line,
        });
        i += 1;
    }
    out
}

/// The index past the `}` (or `)`) that closes the bracket at `open`; the
/// end where none does.
pub fn closing(tokens: &[Token], open: usize) -> usize {
    let (o, c) = match tokens.get(open).map(|t| t.text.as_str()) {
        Some("{") => ("{", "}"),
        Some("(") => ("(", ")"),
        Some("[") => ("[", "]"),
        _ => return open + 1,
    };
    let mut depth = 0usize;
    for (i, t) in tokens.iter().enumerate().skip(open) {
        if t.is_punct(o) {
            depth += 1;
        } else if t.is_punct(c) {
            depth -= 1;
            if depth == 0 {
                return i + 1;
            }
        }
    }
    tokens.len()
}

/// The blocks `name { … }` at any depth (`dependencies`, `repositories`):
/// each as the range of tokens inside its braces. One inside another of
/// the same name is in the outer's range too.
pub fn blocks(tokens: &[Token], name: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    for i in 0..tokens.len() {
        if tokens[i].is_word(name) && tokens.get(i + 1).is_some_and(|t| t.is_punct("{")) {
            let end = closing(tokens, i + 1);
            out.push(i + 2..end.saturating_sub(1).max(i + 2));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groovy_and_kotlin_read_alike() {
        let t = tokens("plugins { id 'java' } // c\n/* b\n*/ implementation(\"g:a:1.0\") `java-library` x = \"\"\"a\nb\"\"\"");
        let words: Vec<(Kind, &str, usize)> = t
            .iter()
            .map(|t| (t.kind.clone(), t.text.as_str(), t.line))
            .collect();
        assert_eq!(
            words,
            [
                (Kind::Word, "plugins", 0),
                (Kind::Punct, "{", 0),
                (Kind::Word, "id", 0),
                (Kind::Str, "java", 0),
                (Kind::Punct, "}", 0),
                (Kind::Word, "implementation", 2),
                (Kind::Punct, "(", 2),
                (Kind::Str, "g:a:1.0", 2),
                (Kind::Punct, ")", 2),
                (Kind::Str, "java-library", 2),
                (Kind::Word, "x", 2),
                (Kind::Punct, "=", 2),
                (Kind::Str, "a\nb", 2),
            ]
        );
        let text = "x 'a:b:1.";
        let t = tokens(text);
        assert_eq!(t[1].text, "a:b:1.");
        assert_eq!(t[1].range, 3..9);
        assert_eq!(blocks(&tokens("a { b { c } } b { }"), "b"), [4..5, 9..9]);
    }
}
