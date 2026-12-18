//! `gf` and `gx`: the file name or the URL under the caret, as Vim reads
//! them out of a row (`isfname`'s chars, a `:line:column` after the name; a
//! URL's scheme, its trailing punctuation left out).

use crate::engine::*;
use crate::motion::*;

/// What `gf` opens: a path and its 1-based line and column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileSpec {
    pub path: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

/// A char of a file name, Vim's default `isfname` (`@,48-57,/,.,-,_,+,,,#,$,%,~,=`,
/// and `\` on Windows); any char past ASCII but white space counts.
fn is_fname(c: char, windows: bool) -> bool {
    c.is_ascii_alphanumeric()
        || "/.-_+,#$%~=".contains(c)
        || (windows && c == '\\')
        || (!c.is_ascii() && !c.is_whitespace())
}

/// The number at `line[*i..]`, moving past it.
fn number(line: &[char], i: &mut usize) -> Option<usize> {
    let start = *i;
    while *i < line.len() && line[*i].is_ascii_digit() {
        *i += 1;
    }
    let digits: String = line[start..*i].iter().collect();
    digits.parse().ok()
}

/// A `:line` or `:line:column` at `line[at..]`.
fn position(line: &[char], at: usize) -> (Option<usize>, Option<usize>) {
    let mut i = at;
    if line.get(i) != Some(&':') {
        return (None, None);
    }
    i += 1;
    let Some(row) = number(line, &mut i) else {
        return (None, None);
    };
    if line.get(i) == Some(&':') {
        i += 1;
        if let Some(column) = number(line, &mut i) {
            return (Some(row), Some(column));
        }
    }
    (Some(row), None)
}

/// The file name under `col` in `line`, or the first after it on the row:
/// one trailing `.`, `,`, `:`, `;` or `!` left out (but `..`), a drive's
/// `C:` kept on Windows, a `:line[:column]` after it read.
pub(crate) fn file_at(line: &[char], col: usize, windows: bool) -> Option<FileSpec> {
    let fname = |c: char| is_fname(c, windows);
    let mut s = (col..line.len()).find(|&i| fname(line[i]))?;
    while s > 0 && fname(line[s - 1]) {
        s -= 1;
    }
    let run_end = |from: usize| {
        (from..line.len())
            .find(|&i| !fname(line[i]))
            .unwrap_or(line.len())
    };
    let mut e = run_end(s);
    if windows {
        let drive = |i: usize| {
            line.get(i).is_some_and(|c| c.is_ascii_alphabetic())
                && line.get(i + 1) == Some(&':')
                && matches!(line.get(i + 2), Some('\\' | '/'))
                && (i == 0 || !fname(line[i - 1]))
        };
        if s >= 2 && drive(s - 2) {
            s -= 2;
        } else if e == s + 1 && drive(s) {
            e = run_end(s + 2);
        }
    }
    let mut len = e - s;
    if len > 2 && ".,:;!".contains(line[s + len - 1]) && line[s + len - 2] != '.' {
        len -= 1;
    }
    let (row, column) = position(line, s + len);
    Some(FileSpec {
        path: line[s..s + len].iter().collect(),
        line: row,
        column,
    })
}

/// A selected file name with its `:line[:column]` read off its end.
pub(crate) fn file_spec(text: &str) -> Option<FileSpec> {
    let chars: Vec<char> = text.trim().chars().collect();
    let mut cut = chars.len();
    let mut numbers = Vec::new();
    for _ in 0..2 {
        let mut i = cut;
        while i > 0 && chars[i - 1].is_ascii_digit() {
            i -= 1;
        }
        if i == cut || i < 2 || chars[i - 1] != ':' {
            break;
        }
        numbers.insert(0, chars[i..cut].iter().collect::<String>().parse().ok());
        cut = i - 1;
    }
    let (line, column) = match numbers[..] {
        [l] => (l, None),
        [l, c] => (l, c),
        _ => (None, None),
    };
    let path: String = chars[..cut].iter().collect();
    (!path.is_empty()).then_some(FileSpec { path, line, column })
}

/// Where a URL begins at `line[i..]`: `http://`, `https://`, `file://` or
/// `www.`, not inside a word.
fn url_start(line: &[char], i: usize) -> bool {
    if i > 0 && line[i - 1].is_alphanumeric() {
        return false;
    }
    let rest: String = line[i..]
        .iter()
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase();
    ["http://", "https://", "file://", "www."]
        .iter()
        .any(|p| rest.starts_with(p) && line.len() > i + p.len())
}

/// The URL under `col` in `line`, or the first after it on the row, its
/// trailing punctuation (`.,;:!?'"` and closing brackets) left out unless
/// a bracket closes one opened in it; `www.` ones as https.
pub(crate) fn url_at(line: &[char], col: usize) -> Option<String> {
    let mut urls = Vec::new();
    let mut i = 0;
    while i < line.len() {
        if !url_start(line, i) {
            i += 1;
            continue;
        }
        let end = (i..line.len())
            .find(|&j| line[j].is_whitespace() || matches!(line[j], '<' | '>'))
            .unwrap_or(line.len());
        let mut url: Vec<char> = line[i..end].to_vec();
        while let Some(&c) = url.last() {
            let open = match c {
                ')' => '(',
                ']' => '[',
                '}' => '{',
                '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' => {
                    url.pop();
                    continue;
                }
                _ => break,
            };
            let opened = url.iter().filter(|&&x| x == open).count();
            let closed = url.iter().filter(|&&x| x == c).count();
            if opened >= closed {
                break;
            }
            url.pop();
        }
        urls.push((i, end, url));
        i = end;
    }
    let (_, _, url) = urls
        .iter()
        .find(|(s, e, _)| *s <= col && col < *e)
        .or_else(|| urls.iter().find(|(s, _, _)| *s > col))?;
    Some(as_url(&url.iter().collect::<String>()))
}

/// `www.` as an https URL.
fn as_url(text: &str) -> String {
    if text.to_ascii_lowercase().starts_with("www.") {
        format!("https://{text}")
    } else {
        text.to_string()
    }
}

impl Exec<'_> {
    /// The text of the primary visual selection (leaving visual mode), or
    /// the primary caret's row and column in it.
    fn under_caret(&mut self) -> Result<String, (Vec<char>, usize)> {
        if self.visual_kind().is_some() {
            let v = self.view.visual[self.view.visual_primary.min(self.view.visual.len() - 1)];
            let (s, e) = (v.anchor.min(v.head), v.anchor.max(v.head));
            let e = (e + 1).min(self.buf.len_chars());
            let text = self.buf.slice(s..e);
            self.leave_visual(Some(vec![s]));
            return Ok(text);
        }
        let h = self.head();
        let row = row_of(self.buf, h);
        Err((self.buf.line(row).chars().collect(), col_of(self.buf, h)))
    }

    /// `gf`.
    pub fn goto_file(&mut self) {
        let spec = match self.under_caret() {
            Ok(text) => file_spec(&text),
            Err((line, col)) => file_at(&line, col, cfg!(windows)),
        };
        match spec {
            Some(FileSpec { path, line, column }) => {
                self.out.push(Effect::OpenFile { path, line, column })
            }
            None => self.error("E446: No file name under cursor"),
        }
    }

    /// `gx`.
    pub fn open_url(&mut self) {
        let url = match self.under_caret() {
            Ok(text) => Some(as_url(text.trim())).filter(|u| !u.is_empty()),
            Err((line, col)) => url_at(&line, col),
        };
        match url {
            Some(url) => self.out.push(Effect::OpenUrl(url)),
            None => self.fail(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(text: &str, windows: bool) -> Option<(String, Option<usize>, Option<usize>)> {
        let col = text.find('|').unwrap();
        let line: Vec<char> = text.replace('|', "").chars().collect();
        file_at(&line, col, windows).map(|f| (f.path, f.line, f.column))
    }

    fn url(text: &str) -> Option<String> {
        let col = text.find('|').unwrap();
        let line: Vec<char> = text.replace('|', "").chars().collect();
        url_at(&line, col)
    }

    #[test]
    fn file_names() {
        let f = |p: &str, l, c| Some((p.to_string(), l, c));
        assert_eq!(
            file("see |src/main.rs here", false),
            f("src/main.rs", None, None)
        );
        assert_eq!(file("|see src/a.rs", false), f("see", None, None));
        assert_eq!(
            file("at src/|a.rs:12:5.", false),
            f("src/a.rs", Some(12), Some(5))
        );
        assert_eq!(
            file("at |src/a.rs:12, x", false),
            f("src/a.rs", Some(12), None)
        );
        assert_eq!(file("open |a.rs.", false), f("a.rs", None, None));
        assert_eq!(file("open |../", false), f("../", None, None));
        assert_eq!(
            file("in (|~/x-y_z+1.txt)", false),
            f("~/x-y_z+1.txt", None, None)
        );
        assert_eq!(file("   |   ", false), None);
        assert_eq!(
            file("|C:\\w\\a.rs:3", true),
            f("C:\\w\\a.rs", Some(3), None)
        );
        assert_eq!(file("C:\\w\\|a.rs", true), f("C:\\w\\a.rs", None, None));
        assert_eq!(file("C:\\w\\|a.rs", false), f("a.rs", None, None));
        assert_eq!(
            file_spec(" src/a b.rs:4:2 ").map(|f| (f.path, f.line, f.column)),
            f("src/a b.rs", Some(4), Some(2))
        );
    }

    #[test]
    fn urls() {
        let u = |s: &str| Some(s.to_string());
        assert_eq!(url("see |https://a.org/x."), u("https://a.org/x"));
        assert_eq!(url("(see https://a.org/|x)"), u("https://a.org/x"));
        assert_eq!(
            url("|x https://en.wikipedia.org/wiki/A_(b)."),
            u("https://en.wikipedia.org/wiki/A_(b)")
        );
        assert_eq!(url("\"|https://a.org/?q=1\","), u("https://a.org/?q=1"));
        assert_eq!(url("<https://a.org>|"), None);
        assert_eq!(url("go |www.a.org!"), u("https://www.a.org"));
        assert_eq!(url("|file:///tmp/a"), u("file:///tmp/a"));
        assert_eq!(url("no |url here"), None);
        assert_eq!(url("xhttps://a.org |"), None);
    }
}
