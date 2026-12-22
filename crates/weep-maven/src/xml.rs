//! A small, tolerant XML reader for `pom.xml` and Maven's `settings.xml`
//! (no XML crate in WEEP): elements with their names, the chars of their
//! text and of the whole element, their children. A half-typed file still
//! reads: an element never closed ends where its parent or the text does;
//! a stray closing tag is passed over. Comments, processing instructions,
//! `<!DOCTYPE>` and CDATA are skipped (CDATA's text is kept as text).
//! Entities are decoded in [`Element::text`] (the five predefined ones and
//! character references), the ranges stay those of the source.
//!
//! Every range is in chars, as `weep-text`'s positions are.

use std::ops::Range;

/// An element of the document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    /// Its name as written, a prefix kept (`xs:element`).
    pub name: String,
    /// The chars from its `<` to past its closing `>` (or where it ends).
    pub range: Range<usize>,
    /// The chars of its text between its tags, trimmed; an empty range
    /// where the element has none (at the end of its start tag).
    pub text_range: Range<usize>,
    /// Its text, trimmed and decoded; children's text left out.
    pub text: String,
    pub children: Vec<Element>,
}

impl Element {
    /// Its first child named `name`.
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    /// Its children named `name`.
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The text of its first child named `name`, where not empty.
    pub fn child_text(&self, name: &str) -> Option<&str> {
        self.child(name)
            .map(|c| c.text.as_str())
            .filter(|t| !t.is_empty())
    }

    /// The element at a path of child names (`build/plugins`).
    pub fn at(&self, path: &str) -> Option<&Element> {
        path.split('/')
            .filter(|p| !p.is_empty())
            .try_fold(self, |e, name| e.child(name))
    }

    /// The innermost element holding the char `at` and its ancestors,
    /// outermost first (this one included).
    pub fn path_to(&self, at: usize) -> Vec<&Element> {
        let mut out = vec![self];
        let mut here = self;
        while let Some(c) = here
            .children
            .iter()
            .find(|c| c.range.start < at && at <= c.range.end)
        {
            out.push(c);
            here = c;
        }
        out
    }
}

/// A document's top elements (a well-formed one has one: the root).
pub fn parse(text: &str) -> Vec<Element> {
    let chars: Vec<char> = text.chars().collect();
    let mut reader = Reader { s: &chars, i: 0 };
    let mut top = Element {
        range: 0..chars.len(),
        ..Element::default()
    };
    reader.content(&mut top, &mut Vec::new());
    top.children
}

/// The document's root element: its first top element.
pub fn root(text: &str) -> Option<Element> {
    parse(text).into_iter().next()
}

struct Reader<'a> {
    s: &'a [char],
    i: usize,
}

/// Decoded text of the source chars, entities replaced.
pub fn decode(raw: &[char]) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == '&' {
            if let Some(end) = raw[i..].iter().take(12).position(|c| *c == ';') {
                let name: String = raw[i + 1..i + end].iter().collect();
                let c = match name.as_str() {
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "amp" => Some('&'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    n if n.starts_with("#x") => u32::from_str_radix(&n[2..], 16)
                        .ok()
                        .and_then(char::from_u32),
                    n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
                    _ => None,
                };
                if let Some(c) = c {
                    out.push(c);
                    i += end + 1;
                    continue;
                }
            }
        }
        out.push(raw[i]);
        i += 1;
    }
    out
}

impl Reader<'_> {
    fn starts(&self, word: &str) -> bool {
        word.chars()
            .enumerate()
            .all(|(k, c)| self.s.get(self.i + k) == Some(&c))
    }

    /// Past the next `end` (or to the end).
    fn skip_past(&mut self, end: &str) {
        while self.i < self.s.len() && !self.starts(end) {
            self.i += 1;
        }
        self.i = (self.i + end.chars().count()).min(self.s.len());
    }

    fn name_at(&self, mut j: usize) -> (String, usize) {
        let start = j;
        while j < self.s.len() {
            let c = self.s[j];
            if c.is_whitespace() || matches!(c, '>' | '/' | '<' | '=' | '"' | '\'') {
                break;
            }
            j += 1;
        }
        (self.s[start..j].iter().collect(), j)
    }

    /// Reads the content of `parent` up to its closing tag (its name in
    /// `open`'s last), or to a closing tag of an ancestor (left unread),
    /// or the end. Returns whether its own closing tag was read.
    fn content(&mut self, parent: &mut Element, open: &mut Vec<String>) -> bool {
        let mut text: Vec<(usize, usize)> = Vec::new();
        let mut text_start = self.i;
        let flush = |text: &mut Vec<(usize, usize)>, from: usize, to: usize| {
            if from < to {
                text.push((from, to));
            }
        };
        while self.i < self.s.len() {
            if self.s[self.i] != '<' {
                self.i += 1;
                continue;
            }
            flush(&mut text, text_start, self.i);
            text_start = self.i;
            if self.starts("<!--") {
                self.skip_past("-->");
            } else if self.starts("<![CDATA[") {
                let from = self.i + 9;
                self.skip_past("]]>");
                let to = self.i.saturating_sub(3).max(from);
                text.push((from, to));
            } else if self.starts("<?") {
                self.skip_past("?>");
            } else if self.starts("<!") {
                self.skip_past(">");
            } else if self.starts("</") {
                let (name, after) = self.name_at(self.i + 2);
                if open.last() == Some(&name) {
                    let close_start = self.i;
                    self.i = after;
                    self.skip_past(">");
                    parent.range.end = self.i;
                    finish_text(parent, self.s, &text, close_start);
                    return true;
                }
                if open.contains(&name) {
                    // An ancestor's: this element was never closed.
                    break;
                }
                // A stray closing tag.
                self.i = after;
                self.skip_past(">");
            } else {
                let start = self.i;
                let (name, after) = self.name_at(self.i + 1);
                if name.is_empty() {
                    self.i += 1;
                    text_start = self.i;
                    continue;
                }
                self.i = after;
                // The attributes, to the tag's end (a quoted `>` passed).
                let mut quote: Option<char> = None;
                let mut self_closing = false;
                let mut ended = false;
                while self.i < self.s.len() {
                    let c = self.s[self.i];
                    match quote {
                        Some(q) if c == q => quote = None,
                        Some(_) => {}
                        None if c == '"' || c == '\'' => quote = Some(c),
                        None if c == '>' => {
                            self_closing = self.i > 0 && self.s[self.i - 1] == '/';
                            self.i += 1;
                            ended = true;
                            break;
                        }
                        // A tag never ended: a new one starts here.
                        None if c == '<' => break,
                        None => {}
                    }
                    self.i += 1;
                }
                let mut element = Element {
                    name: name.clone(),
                    range: start..self.i,
                    text_range: self.i..self.i,
                    ..Element::default()
                };
                if ended && !self_closing {
                    open.push(name);
                    let own = self.content(&mut element, open);
                    open.pop();
                    if !own {
                        element.range.end = self.i;
                    }
                }
                parent.children.push(element);
            }
            text_start = self.i;
        }
        let end = self.i.min(self.s.len());
        flush(&mut text, text_start, end);
        finish_text(parent, self.s, &text, end);
        false
    }
}

/// Sets `e`'s text from its text runs (source char ranges), trimmed; an
/// element with none has an empty range at `end` (its closing tag's
/// start), or after its start tag where it has children.
fn finish_text(e: &mut Element, s: &[char], runs: &[(usize, usize)], end: usize) {
    let joined: Vec<(usize, char)> = runs
        .iter()
        .flat_map(|(a, b)| (*a..*b).map(|i| (i, s[i])))
        .collect();
    let first = joined.iter().position(|(_, c)| !c.is_whitespace());
    let last = joined.iter().rposition(|(_, c)| !c.is_whitespace());
    match (first, last) {
        (Some(a), Some(b)) => {
            let raw: Vec<char> = joined[a..=b].iter().map(|(_, c)| *c).collect();
            e.text = decode(&raw);
            e.text_range = joined[a].0..joined[b].0 + 1;
        }
        _ => {
            e.text.clear();
            let at = if e.children.is_empty() {
                // Where the caret would type a value: after the start tag.
                runs.first().map_or(end, |(a, _)| *a)
            } else {
                end
            };
            e.text_range = at..at;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slice(text: &str, r: Range<usize>) -> String {
        text.chars().skip(r.start).take(r.len()).collect()
    }

    #[test]
    fn a_pom_reads_with_its_ranges() {
        let text = "<?xml version=\"1.0\"?>\n<!-- é -->\n<project xmlns=\"x\">\n  <groupId>g</groupId>\n  <dependencies>\n    <dependency><artifactId>a&amp;b</artifactId><version> 1.0 </version></dependency>\n  </dependencies>\n  <empty/>\n</project>\n";
        let root = root(text).unwrap();
        assert_eq!(root.name, "project");
        assert_eq!(root.child_text("groupId"), Some("g"));
        let dep = root.at("dependencies/dependency").unwrap();
        assert_eq!(dep.child_text("artifactId"), Some("a&b"));
        let v = dep.child("version").unwrap();
        assert_eq!(v.text, "1.0");
        assert_eq!(slice(text, v.text_range.clone()), "1.0");
        assert!(root.child("empty").unwrap().children.is_empty());
        assert_eq!(
            slice(text, root.range.clone()).lines().last(),
            Some("</project>")
        );
    }

    #[test]
    fn a_half_typed_pom_still_reads() {
        let text =
            "<project>\n <dependencies>\n  <dependency>\n   <groupId>g</groupId>\n   <version>1.";
        let root = root(text).unwrap();
        let dep = root.at("dependencies/dependency").unwrap();
        assert_eq!(dep.child_text("groupId"), Some("g"));
        let v = dep.child("version").unwrap();
        assert_eq!(v.text, "1.");
        assert_eq!(v.text_range.end, text.chars().count());
        // An element never closed ends at its parent's close.
        let text = "<project><a><b>x</b></project><other/>";
        let all = parse(text);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].child("a").unwrap().child_text("b"), Some("x"));
        // An empty value: the caret's place after the start tag.
        let text = "<p><version></version></p>";
        let v = super::root(text)
            .unwrap()
            .child("version")
            .cloned()
            .unwrap();
        assert_eq!(v.text_range, 12..12);
        let path: Vec<_> = super::root(text)
            .unwrap()
            .path_to(12)
            .iter()
            .map(|e| e.name.clone())
            .collect();
        assert_eq!(path, ["p", "version"]);
    }

    #[test]
    fn cdata_and_references() {
        let text = "<a><![CDATA[x<y]]> &#65;&#x42;&bogus;</a>";
        assert_eq!(root(text).unwrap().text, "x<y AB&bogus;");
    }
}
