//! Hover and documentation text as plain lines. Servers answer in Markdown
//! (rust-analyzer always does); WEEP's popups paint lines, a code block's in
//! the editor face, so this keeps the text and drops the markers: headings,
//! emphasis, inline code ticks, fences, and a rule becomes a separator.

use lsp_types::{Documentation, Hover, HoverContents, MarkedString, MarkupContent};

/// One line of a popup: in the mono face when it came from a code block;
/// a separator for a horizontal rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub code: bool,
    pub separator: bool,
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
            });
            continue;
        }
        let text = trimmed.trim_start_matches('#').trim_start();
        out.push(Line {
            text: strip_inline(text),
            code: false,
            separator: false,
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
                    separator: false
                },
                Line {
                    text: String::new(),
                    code: false,
                    separator: true
                },
                Line {
                    text: "Title".into(),
                    code: false,
                    separator: false
                },
                Line {
                    text: String::new(),
                    code: false,
                    separator: false
                },
                Line {
                    text: "Some code and bold and it link.".into(),
                    code: false,
                    separator: false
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
