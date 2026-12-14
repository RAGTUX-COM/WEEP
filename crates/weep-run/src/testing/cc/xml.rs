//! The little of XML that the C and C++ test tools' reports need: Catch2's
//! `xml` reporter (streamed on the run's standard output, so read as its
//! lines arrive) and CTest's JUnit file (read whole at the end). Start
//! tags with their attributes, end tags and text, entities read;
//! comments, processing instructions and a doctype skipped, CDATA as
//! text. No namespaces and no validation: a report that is not well
//! formed still gives what it has.

/// One piece of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    Start {
        name: String,
        attrs: Vec<(String, String)>,
        /// `<x/>`: no end tag follows.
        empty: bool,
    },
    End {
        name: String,
    },
    Text(String),
}

impl Token {
    /// An attribute of a start tag.
    pub fn attr(&self, key: &str) -> Option<&str> {
        match self {
            Token::Start { attrs, .. } => attrs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str()),
            _ => None,
        }
    }
}

/// Reads a document handed over in pieces (lines), giving each token once
/// it is whole.
#[derive(Debug, Default)]
pub struct XmlStream {
    pending: String,
}

impl XmlStream {
    /// The tokens that `chunk` completes.
    pub fn feed(&mut self, chunk: &str) -> Vec<Token> {
        self.pending.push_str(chunk);
        let mut out = Vec::new();
        let mut at = 0;
        let text = self.pending.as_str();
        while at < text.len() {
            let rest = &text[at..];
            if !rest.starts_with('<') {
                // Text runs to the next tag; held until that tag comes, so a
                // text split over lines is one token.
                let Some(end) = rest.find('<') else { break };
                out.push(Token::Text(unescape(&rest[..end])));
                at += end;
                continue;
            }
            let skip_to = |close: &str| rest.find(close).map(|i| i + close.len());
            if rest.starts_with("<!--") {
                let Some(end) = skip_to("-->") else { break };
                at += end;
            } else if let Some(body) = rest.strip_prefix("<![CDATA[") {
                let Some(end) = body.find("]]>") else { break };
                out.push(Token::Text(body[..end].to_string()));
                at += "<![CDATA[".len() + end + 3;
            } else if rest.starts_with("<?") {
                let Some(end) = skip_to("?>") else { break };
                at += end;
            } else if rest.starts_with("<!") {
                let Some(end) = skip_to(">") else { break };
                at += end;
            } else {
                let Some(end) = tag_end(rest) else { break };
                out.extend(tag(&rest[1..end]));
                at += end + 1;
            }
        }
        self.pending.drain(..at);
        out
    }

    /// What is left at the document's end: text after the last tag.
    pub fn finish(&mut self) -> Vec<Token> {
        let rest = std::mem::take(&mut self.pending);
        if rest.is_empty() || rest.starts_with('<') {
            return Vec::new();
        }
        vec![Token::Text(unescape(&rest))]
    }
}

/// Every token of a whole document.
pub fn tokens(document: &str) -> Vec<Token> {
    let mut stream = XmlStream::default();
    let mut out = stream.feed(document);
    out.extend(stream.finish());
    out
}

/// The byte of the `>` closing the tag `text` starts with, quotes minded.
fn tag_end(text: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in text.char_indices().skip(1) {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '>') => return Some(i),
            _ => {}
        }
    }
    None
}

/// A tag's inside (between `<` and `>`).
fn tag(inside: &str) -> Option<Token> {
    if let Some(name) = inside.strip_prefix('/') {
        return Some(Token::End {
            name: name.trim().to_string(),
        });
    }
    let (inside, empty) = match inside.trim_end().strip_suffix('/') {
        Some(body) => (body, true),
        None => (inside, false),
    };
    let name_end = inside
        .find(|c: char| c.is_whitespace())
        .unwrap_or(inside.len());
    let name = inside[..name_end].to_string();
    if name.is_empty() {
        return None;
    }
    let mut attrs = Vec::new();
    let mut rest = inside[name_end..].trim_start();
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].trim().to_string();
        let value = rest[eq + 1..].trim_start();
        let Some(quote) = value.chars().next().filter(|c| *c == '"' || *c == '\'') else {
            break;
        };
        let Some(close) = value[1..].find(quote) else {
            break;
        };
        attrs.push((key, unescape(&value[1..1 + close])));
        rest = value[close + 2..].trim_start();
    }
    Some(Token::Start { name, attrs, empty })
}

/// Text with its entities read (`&lt;`, `&#10;`, `&#x1F;`).
pub fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let Some(semi) = rest.find(';').filter(|s| *s <= 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..semi];
        let c = match entity {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .map(|hex| u32::from_str_radix(hex, 16).ok())
                .unwrap_or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(name: &str, attrs: &[(&str, &str)], empty: bool) -> Token {
        Token::Start {
            name: name.into(),
            attrs: attrs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            empty,
        }
    }

    #[test]
    fn a_document_reads_the_same_whole_or_line_by_line() {
        let doc = "<?xml version=\"1.0\"?>\n<!-- a note -->\n<Run name=\"a &gt; b\" n='1'>\n  \
                   <Case name=\"x &amp; &quot;y&quot;\" line=\"5\">\n    <Out>\nline one\n\
                   line &lt;two&gt;\n    </Out>\n    <Done ok=\"true\"/>\n  </Case>\n\
                   <![CDATA[raw <text>]]>\n</Run>\n";
        let whole: Vec<Token> = tokens(doc)
            .into_iter()
            .filter(|t| !matches!(t, Token::Text(s) if s.trim().is_empty()))
            .collect();
        assert_eq!(
            whole,
            vec![
                start("Run", &[("name", "a > b"), ("n", "1")], false),
                start("Case", &[("name", "x & \"y\""), ("line", "5")], false),
                start("Out", &[], false),
                Token::Text("\nline one\nline <two>\n    ".into()),
                Token::End { name: "Out".into() },
                start("Done", &[("ok", "true")], true),
                Token::End {
                    name: "Case".into()
                },
                Token::Text("raw <text>".into()),
                Token::End { name: "Run".into() },
            ]
        );
        let mut stream = XmlStream::default();
        let mut lines = Vec::new();
        for line in doc.lines() {
            lines.extend(stream.feed(&format!("{line}\n")));
        }
        lines.extend(stream.finish());
        let lines: Vec<Token> = lines
            .into_iter()
            .filter(|t| !matches!(t, Token::Text(s) if s.trim().is_empty()))
            .collect();
        assert_eq!(lines, whole);
        assert_eq!(whole[1].attr("line"), Some("5"));
        assert_eq!(whole[1].attr("nope"), None);
    }

    #[test]
    fn a_tag_waits_for_its_end_and_quotes_hold_a_bracket() {
        let mut stream = XmlStream::default();
        assert_eq!(stream.feed("<Case name=\"a > b\""), vec![]);
        assert_eq!(
            stream.feed(" line=\"1\">"),
            vec![start("Case", &[("name", "a > b"), ("line", "1")], false)]
        );
        assert_eq!(stream.feed("tail"), vec![]);
        assert_eq!(stream.finish(), vec![Token::Text("tail".into())]);
    }

    #[test]
    fn entities_read_and_a_stray_ampersand_stays() {
        assert_eq!(
            unescape("a &lt; b &#65;&#x42; & c &bogus;"),
            "a < b AB & c &bogus;"
        );
        assert_eq!(unescape("plain"), "plain");
    }
}
