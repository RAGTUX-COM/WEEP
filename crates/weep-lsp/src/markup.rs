//! Hover and documentation text as plain lines. Servers answer in Markdown
//! (rust-analyzer always does); WEEP's popups paint lines, a code block's in
//! the editor face, so this keeps the text and drops the markers: headings,
//! emphasis, inline code ticks, fences, and a rule becomes a separator.

use lsp_types::{Documentation, Hover, HoverContents, MarkedString, MarkupContent};

/// One line of a popup: in the mono face when it came from a code block;
/// a separator for a horizontal rule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub code: bool,
    pub separator: bool,
    /// A card's title: what the documentation is of.
    pub title: bool,
    /// The address a line that is one link alone leads to (the HTML
    /// server's "MDN Reference"): the app opens it on a click.
    pub link: Option<String>,
    /// The parts of `text` drawn in a form of their own, in order: inline
    /// code and links inside the prose.
    pub runs: Vec<Run>,
}

/// A part of a line's text (bytes): inline code (a chip), a link to a web
/// page (its ` ↗` included), or both.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub range: std::ops::Range<usize>,
    pub code: bool,
    pub link: Option<String>,
}

/// The mark after a link's text.
const ARROW: &str = " ↗";

/// A prose line's text with its inline code and web links as runs. Where
/// the line's pieces do not add up to what [`strip_inline`] makes of it
/// whole (emphasis across a link, an image), that plain text with no runs.
fn inline(text: &str) -> (String, Vec<Run>) {
    let whole = strip_inline(text);
    let web = |url: &str| url.starts_with("https://") || url.starts_with("http://");
    // (text, code, link)
    let mut pieces: Vec<(String, bool, Option<String>)> = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '`' {
            if let Some(end) = rest[1..].find('`') {
                pieces.push((std::mem::take(&mut plain), false, None));
                pieces.push((rest[1..1 + end].to_string(), true, None));
                rest = &rest[end + 2..];
                continue;
            }
        } else if c == '[' && !plain.ends_with('!') {
            let link = rest.find("](").and_then(|mid| {
                let close = mid + 2 + rest[mid + 2..].find(')')?;
                let (label, url) = (&rest[1..mid], &rest[mid + 2..close]);
                (web(url) && !label.contains(['[', ']'])).then_some((label, url, close + 1))
            });
            if let Some((label, url, after)) = link {
                pieces.push((std::mem::take(&mut plain), false, None));
                let code = label.len() > 2
                    && label.starts_with('`')
                    && label.ends_with('`')
                    && !label[1..label.len() - 1].contains('`');
                let label = if code {
                    label[1..label.len() - 1].to_string()
                } else {
                    strip_inline(label)
                };
                pieces.push((label, code, Some(url.to_string())));
                rest = &rest[after..];
                continue;
            }
        }
        plain.push(c);
        rest = &rest[c.len_utf8()..];
    }
    pieces.push((plain, false, None));
    for piece in pieces.iter_mut().filter(|p| !p.1 && p.2.is_none()) {
        piece.0 = strip_inline(&piece.0);
    }
    let joined: String = pieces.iter().map(|p| p.0.as_str()).collect();
    if joined != whole || pieces.iter().all(|p| !p.1 && p.2.is_none()) {
        return (whole, Vec::new());
    }
    let mut out = String::new();
    let mut runs = Vec::new();
    for (piece, code, link) in pieces {
        let start = out.len();
        out.push_str(&piece);
        if code || link.is_some() {
            if link.is_some() {
                out.push_str(ARROW);
            }
            runs.push(Run {
                range: start..out.len(),
                code,
                link,
            });
        }
    }
    (out, runs)
}

/// The label and address of a line that is nothing but one Markdown link
/// to a web page.
fn whole_link(line: &str) -> Option<(String, String)> {
    let inner = line.strip_prefix('[')?.strip_suffix(')')?;
    let (label, url) = inner.split_once("](")?;
    let web = url.starts_with("https://") || url.starts_with("http://");
    let plain = !label.contains(['[', ']']) && !url.contains(['(', ')', ' ']);
    (web && plain && !label.is_empty()).then(|| (label.to_string(), url.to_string()))
}

/// The Markdown of a hover, as the server sent it.
pub fn hover_markdown(hover: &Hover) -> String {
    match &hover.contents {
        HoverContents::Scalar(s) => marked(s),
        HoverContents::Array(items) => items.iter().map(marked).collect::<Vec<_>>().join("\n\n"),
        HoverContents::Markup(MarkupContent { value, .. }) => value.clone(),
    }
}

fn marked(s: &MarkedString) -> String {
    match s {
        MarkedString::String(s) => s.clone(),
        MarkedString::LanguageString(l) => format!("```{}\n{}\n```", l.language, l.value),
    }
}

/// The Markdown of a completion item's or signature's documentation.
pub fn documentation_markdown(doc: &Documentation) -> String {
    match doc {
        Documentation::String(s) => s.clone(),
        Documentation::MarkupContent(MarkupContent { value, .. }) => value.clone(),
    }
}

/// Markdown as lines: fenced blocks keep their text (marked `code`), a
/// `---` rule is a separator, headings lose their hashes, `**`, `*`, `_`
/// and backtick markers go, blank lines collapse to one.
pub fn lines(markdown: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut in_code = false;
    for raw in markdown.lines() {
        let line = raw.trim_end();
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            out.push(Line {
                text: line.to_string(),
                code: true,
                separator: false,
                ..Line::default()
            });
            continue;
        }
        let trimmed = line.trim();
        // A line of nothing but what goes (a command's link) is blank.
        let gone = !trimmed.is_empty() && strip_inline(trimmed).trim().is_empty();
        if trimmed.is_empty() || gone {
            if out.last().is_some_and(|l| !l.text.is_empty() || l.code) {
                out.push(Line {
                    text: String::new(),
                    code: false,
                    separator: false,
                    ..Line::default()
                });
            }
            continue;
        }
        if trimmed.chars().all(|c| c == '-' || c == '*' || c == '_') && trimmed.len() >= 3 {
            // A rule; a blank line before it is redundant.
            if out.last().is_some_and(|l| l.text.is_empty() && !l.code) {
                out.pop();
            }
            out.push(Line {
                text: String::new(),
                code: false,
                separator: true,
                ..Line::default()
            });
            continue;
        }
        if let Some((label, url)) = whole_link(trimmed) {
            out.push(Line {
                text: strip_inline(&label),
                link: Some(url),
                ..Line::default()
            });
            continue;
        }
        let text = trimmed.trim_start_matches('#').trim_start();
        let (text, runs) = inline(text);
        out.push(Line {
            text,
            runs,
            code: false,
            separator: false,
            ..Line::default()
        });
    }
    while out
        .last()
        .is_some_and(|l| l.text.is_empty() && !l.code && !l.separator)
    {
        out.pop();
    }
    out
}

/// Inline markers removed: backticks, `**`, `__`, single `*` and `_` around
/// words, and `[text](url)` and an HTML anchor `<a href=...>text</a>`
/// reduced to their text. A link to a `command:` address (an editor's
/// command of the server's client, FsAutoComplete's "Open the
/// documentation") is no text WEEP can follow: it goes whole.
fn strip_inline(text: &str) -> String {
    let mut s = anchors(text)
        .replace("**", "")
        .replace("__", "")
        .replace('`', "");
    // Links.
    while let Some(open) = s.find("](") {
        let Some(start) = s[..open].rfind('[') else {
            break;
        };
        let Some(close) = s[open..].find(')') else {
            break;
        };
        // An image (`![alt](url)`, the HTML server's Baseline icon) is a
        // picture the lines cannot show: it goes, with a space after it.
        if s[..start].ends_with('!') {
            let end = open + close + 1;
            let end = end + usize::from(s[end..].starts_with(' '));
            s.replace_range(start - 1..end, "");
            continue;
        }
        let label = s[start + 1..open].to_string();
        let command = s[open + 2..].starts_with("command:");
        s.replace_range(start..open + close + 1, if command { "" } else { &label });
    }
    // Emphasis around a word: `*word*` or `_word_`.
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if (c == '*' || c == '_') && i + 1 < chars.len() && !chars[i + 1].is_whitespace() {
            if let Some(end) = chars[i + 1..].iter().position(|&x| x == c) {
                let end = i + 1 + end;
                if end > i + 1 && !chars[end - 1].is_whitespace() {
                    out.extend(chars[i + 1..end].iter());
                    i = end + 1;
                    continue;
                }
            }
        }
        out.push(c);
        i += 1;
    }
    unescaped(&out)
}

/// The C# and F# pack's rung 1: Markdown's backslash escapes of
/// punctuation (`stream\.`) and HTML's character references roslyn-ls
/// writes in its hovers (`&nbsp;&nbsp;IOException`) as the characters they
/// stand for.
fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek().is_some_and(char::is_ascii_punctuation) {
            out.extend(chars.next());
            continue;
        }
        out.push(c);
    }
    for (entity, char) in [
        ("&nbsp;", " "),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&amp;", "&"),
    ] {
        out = out.replace(entity, char);
    }
    out
}

/// HTML anchors in `text` as their label, or gone when they lead to a
/// `command:` address.
fn anchors(text: &str) -> String {
    let mut s = text.to_string();
    let mut from = 0;
    while let Some(at) = s[from..].find("<a ").map(|i| from + i) {
        let Some(gt) = s[at..].find('>').map(|i| at + i) else {
            break;
        };
        let Some(end) = s[gt..].find("</a>").map(|i| gt + i) else {
            break;
        };
        let tag = &s[at..gt];
        let command = tag.contains("href='command:") || tag.contains("href=\"command:");
        let label = if command {
            String::new()
        } else {
            s[gt + 1..end].to_string()
        };
        s.replace_range(at..end + "</a>".len(), &label);
        from = at + label.len();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_code_and_links_are_runs() {
        let found = lines("The **`<h1>`** to [HTML](https://m.example/html) and [`<p>`](https://m.example/p), `x`.");
        let line = &found[0];
        assert_eq!(line.text, "The <h1> to HTML ↗ and <p> ↗, x.");
        let parts: Vec<(&str, bool, Option<&str>)> = line
            .runs
            .iter()
            .map(|r| (&line.text[r.range.clone()], r.code, r.link.as_deref()))
            .collect();
        assert_eq!(
            parts,
            [
                ("<h1>", true, None),
                ("HTML ↗", false, Some("https://m.example/html")),
                ("<p> ↗", true, Some("https://m.example/p")),
                ("x", true, None),
            ]
        );
        // No web address, an image, or nothing special: plain as before.
        for plain in [
            "a [b](command:x) c",
            "![i](data:x) _text_",
            "just *words* here",
        ] {
            assert!(lines(plain)[0].runs.is_empty(), "{plain}");
        }
        assert_eq!(lines("![i](data:x) _text_")[0].text, "text");
    }

    #[test]
    fn a_line_that_is_one_web_link_keeps_its_address() {
        let found = lines("Text with [a link](https://a.example/x) inside.\n\n[MDN Reference](https://developer.mozilla.org/docs/Web/HTML)\n\n[Open](command:x.y)");
        assert_eq!(found[0].text, "Text with a link ↗ inside.");
        assert_eq!(found[0].link, None);
        assert_eq!(found[2].text, "MDN Reference");
        assert_eq!(
            found[2].link.as_deref(),
            Some("https://developer.mozilla.org/docs/Web/HTML")
        );
        assert_eq!(found.len(), 3);
    }

    /// roslyn-ls' hover on `Console.WriteLine`, as it sends it.
    #[test]
    fn escapes_and_entities_are_their_characters() {
        let md = "```csharp\nvoid Console.WriteLine(string? value)\n```\n  \nWrites the specified string value, followed by the current line terminator, to the standard output stream\\.  \n  \nExceptions:  \n&nbsp;&nbsp;IOException  \n";
        let text: Vec<String> = lines(md).into_iter().map(|l| l.text).collect();
        assert!(text[2].ends_with("output stream."), "{text:?}");
        assert_eq!(text.last().unwrap(), "  IOException");
        assert_eq!(unescaped(r"a \* b &lt;T&gt; c\\d"), "a * b <T> c\\d");
    }

    #[test]
    fn code_blocks_rules_and_markers() {
        let md = "```rust\nfn main()\n```\n\n---\n\n# Title\n\nSome `code` and **bold** and *it* [link](http://x).\n\n\n";
        let lines = lines(md);
        assert_eq!(
            lines,
            vec![
                Line {
                    text: "fn main()".into(),
                    code: true,
                    separator: false,
                    ..Line::default()
                },
                Line {
                    text: String::new(),
                    code: false,
                    separator: true,
                    ..Line::default()
                },
                Line {
                    text: "Title".into(),
                    code: false,
                    separator: false,
                    ..Line::default()
                },
                Line {
                    text: String::new(),
                    code: false,
                    separator: false,
                    ..Line::default()
                },
                Line {
                    text: "Some code and bold and it link ↗.".into(),
                    runs: vec![
                        Run {
                            range: 5..9,
                            code: true,
                            link: None,
                        },
                        Run {
                            range: 26..34,
                            code: false,
                            link: Some("http://x".into()),
                        },
                    ],
                    ..Line::default()
                },
            ]
        );
    }

    #[test]
    fn an_image_is_left_out() {
        // The HTML server's hover of an element (vscode-langservers-extracted 1.116).
        let md = "![Baseline icon](data:image/svg+xml;base64,PHN2Zz4=) _Widely available across \
                  major browsers (Baseline since 2015)_\n\n[MDN Reference](https://x/div)";
        let texts: Vec<String> = lines(md).into_iter().map(|l| l.text).collect();
        assert_eq!(
            texts,
            [
                "Widely available across major browsers (Baseline since 2015)",
                "",
                "MDN Reference"
            ]
        );
        // A `!` that ends a sentence before a link stays.
        assert_eq!(strip_inline("Done! [more](u)"), "Done! more");
    }

    #[test]
    fn a_command_link_goes_and_an_anchor_is_its_text() {
        // FsAutoComplete 0.83's hover ends so.
        let md = "Adds two numbers.\n\n<a href='command:fsharp.showDocumentation?%5B%5D'>Open the \
                  documentation</a>\n\nFull name: Lib.add";
        let texts: Vec<String> = lines(md).into_iter().map(|l| l.text).collect();
        assert_eq!(texts, ["Adds two numbers.", "", "Full name: Lib.add"]);
        assert_eq!(
            strip_inline("see <a href=\"https://x\">docs</a>."),
            "see docs."
        );
        assert_eq!(strip_inline("[Run](command:x.run) it"), " it");
    }

    #[test]
    fn hover_shapes() {
        let h = Hover {
            contents: HoverContents::Scalar(MarkedString::String("x".into())),
            range: None,
        };
        assert_eq!(hover_markdown(&h), "x");
        let h = Hover {
            contents: HoverContents::Array(vec![MarkedString::LanguageString(
                lsp_types::LanguageString {
                    language: "rust".into(),
                    value: "fn f()".into(),
                },
            )]),
            range: None,
        };
        assert_eq!(lines(&hover_markdown(&h))[0].text, "fn f()");
    }
}
