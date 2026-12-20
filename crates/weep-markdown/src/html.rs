//! The HTML a README writes, read into the preview's blocks.
//!
//! GitHub's READMEs open with HTML: a centred logo, a heading, a row of
//! badges, a line of links. [`tokenize`] is a small tolerant tokenizer (no
//! document tree, no error recovery beyond skipping what it cannot read);
//! [`Builder`] folds its tokens into [`Block`]s: `p`, `div` and `center`
//! with their `align`, `h1` to `h6`, `blockquote`, lists, `pre`, `hr`,
//! `details` and `summary`, and inline `strong`/`b`, `em`/`i`, `code`/`kbd`,
//! `s`/`del`, `a href`, `br`, `img` and `picture`. Any other tag stands
//! for its text; comments, `script` and `style` show nothing. A tag is never
//! shown as text.
//!
//! An HTML block may leave an element open for the Markdown after it (a
//! `<details>` whose body is Markdown, a `<div align="center">` round a
//! paragraph): the builder keeps its open elements across the blocks of one
//! container and takes the Markdown blocks into the innermost.

use crate::blocks::{flatten, push_text, Align, Block, Image, Inline, Item, Kind, Text};
use std::ops::Range;

/// A token of HTML: a tag, text, or something shown as nothing (a comment,
/// a doctype, `script` or `style` with their contents).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tok<'a> {
    Start {
        /// Lower case.
        name: String,
        attrs: Vec<(String, String)>,
    },
    End {
        name: String,
    },
    Text(&'a str),
    Nothing,
}

impl Tok<'_> {
    fn attr(&self, key: &str) -> Option<&str> {
        match self {
            Tok::Start { attrs, .. } => attrs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str()),
            _ => None,
        }
    }
}

fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b':' || b == b'_'
}

/// `s` as tokens with their byte ranges. Never fails: what is not a tag is
/// text, an unterminated tag runs to the end.
pub(crate) fn tokenize(s: &str) -> Vec<(Tok<'_>, Range<usize>)> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut text_start = 0;
    let mut i = 0;
    let find = |from: usize, needle: &str| s[from.min(s.len())..].find(needle).map(|p| from + p);
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        let next = b.get(i + 1).copied().unwrap_or(0);
        let (tok, end) = if s[i..].starts_with("<!--") {
            let end = find(i + 4, "-->").map_or(s.len(), |p| p + 3);
            (Tok::Nothing, end)
        } else if next == b'!' || next == b'?' {
            (Tok::Nothing, find(i, ">").map_or(s.len(), |p| p + 1))
        } else if next == b'/' && b.get(i + 2).is_some_and(u8::is_ascii_alphabetic) {
            let mut j = i + 2;
            while j < b.len() && is_name_byte(b[j]) {
                j += 1;
            }
            let name = s[i + 2..j].to_ascii_lowercase();
            (Tok::End { name }, find(j, ">").map_or(s.len(), |p| p + 1))
        } else if next.is_ascii_alphabetic() {
            start_tag(s, i)
        } else {
            i += 1;
            continue;
        };
        if text_start < i {
            out.push((Tok::Text(&s[text_start..i]), text_start..i));
        }
        // A script's or a style's text is not shown.
        let end = match &tok {
            Tok::Start { name, .. } if name == "script" || name == "style" => {
                let close = format!("</{name}");
                let lower = s[end..].to_ascii_lowercase();
                match lower.find(&close) {
                    Some(p) => find(end + p, ">").map_or(s.len(), |q| q + 1),
                    None => s.len(),
                }
            }
            _ => end,
        };
        let tok = match tok {
            Tok::Start { name, .. } if name == "script" || name == "style" => Tok::Nothing,
            t => t,
        };
        out.push((tok, i..end));
        i = end;
        text_start = end;
    }
    if text_start < s.len() {
        out.push((Tok::Text(&s[text_start..]), text_start..s.len()));
    }
    out
}

/// The start tag at `at` (`<` then a letter) and the byte after it.
fn start_tag(s: &str, at: usize) -> (Tok<'_>, usize) {
    let b = s.as_bytes();
    let mut j = at + 1;
    while j < b.len() && is_name_byte(b[j]) {
        j += 1;
    }
    let name = s[at + 1..j].to_ascii_lowercase();
    let mut attrs = Vec::new();
    loop {
        while j < b.len() && (b[j].is_ascii_whitespace() || b[j] == b'/') {
            j += 1;
        }
        if j >= b.len() {
            break;
        }
        if b[j] == b'>' {
            j += 1;
            break;
        }
        let k = j;
        while j < b.len() && !b[j].is_ascii_whitespace() && !b"=>/".contains(&b[j]) {
            j += 1;
        }
        if j == k {
            // A stray `=`: step over it.
            j += 1;
            continue;
        }
        let key = s[k..j].to_ascii_lowercase();
        let mut p = j;
        while p < b.len() && b[p].is_ascii_whitespace() {
            p += 1;
        }
        let mut value = String::new();
        if b.get(p) == Some(&b'=') {
            p += 1;
            while p < b.len() && b[p].is_ascii_whitespace() {
                p += 1;
            }
            match b.get(p) {
                Some(&q) if q == b'"' || q == b'\'' => {
                    let end = s[p + 1..].find(q as char).map_or(s.len(), |e| p + 1 + e);
                    value = decode_entities(&s[p + 1..end]);
                    p = (end + 1).min(s.len());
                }
                _ => {
                    let v = p;
                    while p < b.len() && !b[p].is_ascii_whitespace() && b[p] != b'>' {
                        p += 1;
                    }
                    value = decode_entities(&s[v..p]);
                }
            }
            j = p;
        }
        attrs.push((key, value));
    }
    (Tok::Start { name, attrs }, j)
}

/// `&amp;`, `&#169;` and `&#xA9;` and the named references a README uses.
pub(crate) fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let end = rest[1..]
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '#')
            .map(|e| e + 1);
        let decoded = match end {
            Some(e) if rest.as_bytes()[e] == b';' => {
                let name = &rest[1..e];
                let c = if let Some(num) = name.strip_prefix('#') {
                    let n = match num.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => num.parse().ok(),
                    };
                    n.and_then(char::from_u32)
                } else {
                    named_entity(name)
                };
                c.map(|c| (c, e + 1))
            }
            _ => None,
        };
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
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

fn named_entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "middot" => '·',
        "bull" => '•',
        "hellip" => '…',
        "ndash" => '–',
        "mdash" => '—',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "laquo" => '«',
        "raquo" => '»',
        "times" => '×',
        "divide" => '÷',
        "deg" => '°',
        "plusmn" => '±',
        "para" => '¶',
        "sect" => '§',
        "larr" => '←',
        "rarr" => '→',
        "uarr" => '↑',
        "darr" => '↓',
        "harr" => '↔',
        "check" => '✓',
        "star" => '☆',
        "hearts" => '♥',
        "euro" => '€',
        "pound" => '£',
        "yen" => '¥',
        "cent" => '¢',
        "zwj" => '\u{200d}',
        "zwnj" => '\u{200c}',
        _ => return None,
    })
}

/// An image's `width` or `height`: pixels, or a share of the page's width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dim {
    Px(f32),
    Percent(f32),
}

impl Dim {
    /// `112`, `112px` or `50%`; anything else is no size.
    pub fn parse(s: &str) -> Option<Dim> {
        let s = s.trim();
        let (num, percent) = match s.strip_suffix('%') {
            Some(n) => (n, true),
            None => (s.strip_suffix("px").unwrap_or(s), false),
        };
        let n: f32 = num.trim().parse().ok()?;
        if !n.is_finite() || n <= 0. {
            return None;
        }
        Some(if percent { Dim::Percent(n) } else { Dim::Px(n) })
    }
}

/// The styles open while reading inline content, Markdown's and HTML's.
#[derive(Default)]
pub(crate) struct InlineState {
    pub strong: usize,
    pub emphasis: usize,
    pub strike: usize,
    pub code: usize,
    /// Each open link's destination; `None` for an `<a>` without `href`.
    pub links: Vec<Option<String>>,
    /// The `<source>`s of the `<picture>` being read.
    pub picture: Option<Sources>,
}

/// A `<picture>`'s sources by colour scheme.
#[derive(Default)]
pub(crate) struct Sources {
    dark: Option<String>,
    light: Option<String>,
    any: Option<String>,
}

impl InlineState {
    pub fn style(&self) -> crate::blocks::Style {
        crate::blocks::Style {
            strong: self.strong > 0,
            emphasis: self.emphasis > 0,
            strike: self.strike > 0,
            code: self.code > 0,
            link: self.links.last().cloned().flatten(),
        }
    }
}

/// What an inline tag gives besides a change of style.
pub(crate) enum Inlined {
    /// A style changed, or the tag shows nothing (an unknown inline tag).
    Styled,
    Text(&'static str),
    Image(Image),
    /// Not an inline tag: a block's.
    Block,
}

/// The first URL of a `srcset`.
fn first_src(srcset: &str) -> Option<String> {
    let first = srcset.split(',').next()?.split_whitespace().next()?;
    Some(first.to_string())
}

/// Applies an inline tag to `state`.
pub(crate) fn inline_tag(tok: &Tok, state: &mut InlineState) -> Inlined {
    let dec = |n: &mut usize| *n = n.saturating_sub(1);
    match tok {
        Tok::Start { name, .. } => match name.as_str() {
            "strong" | "b" => state.strong += 1,
            "em" | "i" | "cite" | "var" | "dfn" => state.emphasis += 1,
            "s" | "strike" | "del" => state.strike += 1,
            "code" | "kbd" | "samp" | "tt" => state.code += 1,
            "a" => state.links.push(tok.attr("href").map(str::to_string)),
            "br" => return Inlined::Text("\n"),
            "picture" => state.picture = Some(Sources::default()),
            "source" => {
                if let (Some(sources), Some(src)) = (
                    state.picture.as_mut(),
                    tok.attr("srcset").and_then(first_src),
                ) {
                    let media = tok.attr("media").unwrap_or("").to_ascii_lowercase();
                    let slot = if media.contains("dark") {
                        &mut sources.dark
                    } else if media.contains("light") {
                        &mut sources.light
                    } else {
                        &mut sources.any
                    };
                    slot.get_or_insert(src);
                }
            }
            "img" => {
                let src = tok
                    .attr("src")
                    .map(str::to_string)
                    .or_else(|| tok.attr("srcset").and_then(first_src));
                let sources = state.picture.as_ref();
                let src = src
                    .filter(|s| !s.is_empty())
                    .or_else(|| sources.and_then(|s| s.any.clone()))
                    .unwrap_or_default();
                return Inlined::Image(Image {
                    src,
                    alt: tok.attr("alt").unwrap_or("").to_string(),
                    title: tok.attr("title").unwrap_or("").to_string(),
                    link: state.links.last().cloned().flatten(),
                    width: tok.attr("width").and_then(Dim::parse),
                    height: tok.attr("height").and_then(Dim::parse),
                    dark: sources.and_then(|s| s.dark.clone()),
                    light: sources.and_then(|s| s.light.clone()),
                });
            }
            n if is_block(n) => return Inlined::Block,
            _ => {}
        },
        Tok::End { name } => match name.as_str() {
            "strong" | "b" => dec(&mut state.strong),
            "em" | "i" | "cite" | "var" | "dfn" => dec(&mut state.emphasis),
            "s" | "strike" | "del" => dec(&mut state.strike),
            "code" | "kbd" | "samp" | "tt" => dec(&mut state.code),
            "a" => {
                state.links.pop();
            }
            "picture" => state.picture = None,
            n if is_block(n) => return Inlined::Block,
            _ => {}
        },
        Tok::Text(_) | Tok::Nothing => {}
    }
    Inlined::Styled
}

/// The tags that make or end a block of their own.
fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "center"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "main"
            | "nav"
            | "aside"
            | "figure"
            | "figcaption"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "details"
            | "summary"
            | "blockquote"
            | "ul"
            | "ol"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "pre"
            | "hr"
            | "table"
            | "thead"
            | "tbody"
            | "tfoot"
            | "tr"
            | "td"
            | "th"
            | "caption"
    )
}

fn align_of(tok: &Tok) -> Align {
    match tok.attr("align").map(str::to_ascii_lowercase).as_deref() {
        Some("center") | Some("middle") => Align::Center,
        Some("right") => Align::Right,
        Some("left") => Align::Left,
        _ => Align::None,
    }
}

/// An element open in the builder.
struct Frame {
    tag: String,
    kind: FrameKind,
    blocks: Vec<Block>,
    /// The line its start tag is on.
    start: usize,
}

enum FrameKind {
    Root,
    /// `p`, `div`, `center` and their kin: their `align`.
    Box(Align),
    Heading(u8, Align),
    Details {
        open: bool,
        summary: Option<Text>,
    },
    Summary,
    Quote,
    List {
        start: Option<u64>,
        items: Vec<Item>,
    },
    Item,
    /// Tables, rows, cells and description lists: a block break, no more.
    Plain,
}

/// Folds HTML tokens, and the Markdown blocks between HTML blocks, into
/// blocks.
pub(crate) struct Builder {
    frames: Vec<Frame>,
    /// The inline content being read and its lines.
    para: Vec<Inline>,
    para_lines: Option<Range<usize>>,
    state: InlineState,
    /// The line last read.
    line: usize,
}

impl Builder {
    pub fn new() -> Builder {
        Builder {
            frames: vec![Frame {
                tag: String::new(),
                kind: FrameKind::Root,
                blocks: Vec::new(),
                start: 0,
            }],
            para: Vec::new(),
            para_lines: None,
            state: InlineState::default(),
            line: 0,
        }
    }

    /// Whether an element is still open, waiting for its end tag.
    pub fn is_open(&self) -> bool {
        self.frames.len() > 1
    }

    /// Reads an HTML block whose first line is source line `first_line`.
    pub fn feed(&mut self, html: &str, first_line: usize) {
        let tokens = tokenize(html);
        let mut line = first_line;
        let mut at = 0;
        // The line of byte `pos`, read forwards only.
        let mut line_at = |pos: usize| {
            if pos > at {
                line += html[at..pos].matches('\n').count();
                at = pos;
            }
            line
        };
        let mut ix = 0;
        while ix < tokens.len() {
            let (tok, range) = &tokens[ix];
            self.line = line_at(range.start);
            ix += 1;
            match tok {
                Tok::Nothing => {}
                Tok::Text(t) => {
                    // Its line is its first word's.
                    let lead = t.len() - t.trim_start().len();
                    self.line = line_at(range.start + lead);
                    self.text(&decode_entities(t));
                }
                Tok::Start { name, .. } if name == "pre" => {
                    // Its text as it is, up to its end tag.
                    let start = self.line;
                    let mut code = String::new();
                    while ix < tokens.len() {
                        let (tok, range) = &tokens[ix];
                        ix += 1;
                        match tok {
                            Tok::End { name } if name == "pre" => {
                                self.line = line_at(range.start);
                                break;
                            }
                            Tok::Text(t) => code.push_str(&decode_entities(t)),
                            Tok::Start { name, .. } if name == "br" => code.push('\n'),
                            _ => {}
                        }
                        self.line = line_at(range.end);
                    }
                    let code = code.strip_prefix('\n').unwrap_or(&code).trim_end();
                    let block = Block {
                        kind: Kind::Code {
                            info: String::new(),
                            text: code.to_string(),
                        },
                        lines: start..self.line + 1,
                    };
                    self.push_block(block);
                }
                Tok::Start { .. } | Tok::End { .. } => self.tag(tok),
            }
        }
        self.line = line_at(html.trim_end().len());
    }

    /// A Markdown block read between HTML blocks: into the innermost open
    /// element.
    pub fn push_block(&mut self, block: Block) {
        self.flush();
        self.line = self.line.max(block.lines.end.saturating_sub(1));
        self.top().blocks.push(block);
    }

    /// The blocks done, when no element is open (else nothing yet).
    pub fn take_done(&mut self) -> Vec<Block> {
        if self.is_open() {
            return Vec::new();
        }
        self.flush();
        std::mem::take(&mut self.frames[0].blocks)
    }

    /// Every block, the elements still open closed at the end.
    pub fn finish(mut self) -> Vec<Block> {
        while self.is_open() {
            self.close_top();
        }
        self.flush();
        std::mem::take(&mut self.frames[0].blocks)
    }

    fn top(&mut self) -> &mut Frame {
        self.frames.last_mut().expect("the root frame")
    }

    fn text(&mut self, t: &str) {
        // Whitespace runs as one space, none at a line's start.
        let mut s = String::with_capacity(t.len());
        let mut space = self.para_ends_in_space();
        for c in t.chars() {
            if c.is_whitespace() && c != '\u{a0}' {
                if !space {
                    s.push(' ');
                    space = true;
                }
            } else {
                s.push(c);
                space = false;
            }
        }
        if s.is_empty() {
            return;
        }
        let style = self.state.style();
        push_text(&mut self.para, &s, style);
        if s.trim() != "" {
            self.touch_para();
        }
    }

    fn para_ends_in_space(&self) -> bool {
        match self.para.last() {
            None => true,
            Some(Inline::Image(_)) => false,
            Some(Inline::Text(t)) => t.text.ends_with([' ', '\n']),
        }
    }

    fn touch_para(&mut self) {
        let line = self.line;
        let lines = self.para_lines.get_or_insert(line..line + 1);
        lines.end = lines.end.max(line + 1);
    }

    fn tag(&mut self, tok: &Tok) {
        match inline_tag(tok, &mut self.state) {
            Inlined::Styled => return,
            Inlined::Text(s) => {
                let style = self.state.style();
                push_text(&mut self.para, s, style);
                self.touch_para();
                return;
            }
            Inlined::Image(img) => {
                self.para.push(Inline::Image(img));
                self.touch_para();
                return;
            }
            Inlined::Block => {}
        }
        match tok {
            Tok::Start { name, .. } => self.open(name, tok),
            Tok::End { name } => self.close(name),
            _ => {}
        }
    }

    fn open(&mut self, name: &str, tok: &Tok) {
        // A table's cells are set on one line, a space apart; a row is a
        // paragraph.
        if name == "td" || name == "th" {
            if !self.para_ends_in_space() {
                let style = self.state.style();
                push_text(&mut self.para, " ", style);
            }
            if name == "th" {
                self.state.strong += 1;
            }
            return;
        }
        // A `p` or `li` ends at the next of its kind, as in a browser.
        let implied_end = match name {
            "p" => Some("p"),
            "li" => Some("li"),
            "dt" | "dd" => Some(name),
            "tr" => Some("tr"),
            _ => None,
        };
        if let Some(end) = implied_end {
            if self.top().tag == end {
                self.close_top();
            }
        }
        if matches!(
            name,
            "div"
                | "section"
                | "article"
                | "header"
                | "footer"
                | "main"
                | "nav"
                | "aside"
                | "figure"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "details"
                | "blockquote"
                | "ul"
                | "ol"
                | "table"
                | "hr"
                | "pre"
                | "dl"
        ) && self.top().tag == "p"
        {
            self.close_top();
        }
        self.flush();
        let kind = match name {
            "hr" => {
                let line = self.line;
                self.top().blocks.push(Block {
                    kind: Kind::Rule,
                    lines: line..line + 1,
                });
                return;
            }
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "nav"
            | "aside" | "figure" | "figcaption" => FrameKind::Box(align_of(tok)),
            "center" => FrameKind::Box(Align::Center),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                FrameKind::Heading(name.as_bytes()[1] - b'0', align_of(tok))
            }
            "details" => FrameKind::Details {
                open: tok.attr("open").is_some(),
                summary: None,
            },
            "summary" => FrameKind::Summary,
            "blockquote" => FrameKind::Quote,
            "ul" => FrameKind::List {
                start: None,
                items: Vec::new(),
            },
            "ol" => FrameKind::List {
                start: Some(tok.attr("start").and_then(|s| s.parse().ok()).unwrap_or(1)),
                items: Vec::new(),
            },
            "li" => FrameKind::Item,
            _ => FrameKind::Plain,
        };
        let start = self.line;
        self.frames.push(Frame {
            tag: name.to_string(),
            kind,
            blocks: Vec::new(),
            start,
        });
    }

    fn close(&mut self, name: &str) {
        if name == "th" {
            self.state.strong = self.state.strong.saturating_sub(1);
        }
        let Some(ix) = self.frames.iter().rposition(|f| f.tag == name) else {
            return;
        };
        if ix == 0 {
            return;
        }
        while self.frames.len() > ix {
            self.close_top();
        }
    }

    /// Ends the paragraph being read: into the innermost element.
    fn flush(&mut self) {
        let inlines = trim_inlines(std::mem::take(&mut self.para));
        let lines = self.para_lines.take();
        if inlines.is_empty() {
            return;
        }
        let line = self.line;
        self.top().blocks.push(Block {
            kind: Kind::Paragraph(inlines),
            lines: lines.unwrap_or(line..line + 1),
        });
    }

    fn close_top(&mut self) {
        // A heading's and a summary's text is theirs, not a paragraph's.
        let own_text = matches!(self.top().kind, FrameKind::Heading(..) | FrameKind::Summary);
        let text = if own_text {
            self.para_lines = None;
            trimmed(&flatten(std::mem::take(&mut self.para)))
        } else {
            self.flush();
            Text::default()
        };
        let frame = self.frames.pop().expect("an open frame");
        let end = frame
            .blocks
            .iter()
            .map(|b| b.lines.end)
            .max()
            .unwrap_or(0)
            .max(self.line + 1)
            .max(frame.start + 1);
        let lines = frame.start..end;
        let parent = self.top();
        let made = match frame.kind {
            FrameKind::Root => unreachable!("the root is never closed"),
            FrameKind::Box(align) => wrap(align, frame.blocks, &lines),
            FrameKind::Plain => frame.blocks,
            FrameKind::Heading(level, align) => {
                let mut blocks = Vec::new();
                if !text.is_empty() {
                    blocks.push(Block {
                        kind: Kind::Heading {
                            level,
                            text,
                            anchor: String::new(),
                        },
                        lines: lines.clone(),
                    });
                }
                blocks.extend(frame.blocks);
                wrap(align, blocks, &lines)
            }
            FrameKind::Summary => {
                let mut text = text;
                for b in frame.blocks {
                    if let Kind::Paragraph(p) = b.kind {
                        let t = flatten(p);
                        for run in &t.runs {
                            text.push(&t.text[run.range.clone()], &run.style);
                        }
                    }
                }
                if let FrameKind::Details { summary, .. } = &mut parent.kind {
                    *summary = Some(text);
                    Vec::new()
                } else if text.is_empty() {
                    Vec::new()
                } else {
                    vec![Block {
                        kind: Kind::Paragraph(vec![Inline::Text(text)]),
                        lines,
                    }]
                }
            }
            FrameKind::Details { open, summary } => vec![Block {
                kind: Kind::Details {
                    summary: summary.unwrap_or_else(|| Text::plain("Details")),
                    open,
                    blocks: frame.blocks,
                },
                lines,
            }],
            FrameKind::Quote => vec![Block {
                kind: Kind::Quote(frame.blocks),
                lines,
            }],
            FrameKind::List { start, mut items } => {
                // Content outside any `li` is an item of its own.
                if !frame.blocks.is_empty() {
                    items.push(Item {
                        task: None,
                        blocks: frame.blocks,
                        lines: lines.clone(),
                    });
                }
                if items.is_empty() {
                    Vec::new()
                } else {
                    vec![Block {
                        kind: Kind::List {
                            start,
                            tight: true,
                            items,
                        },
                        lines,
                    }]
                }
            }
            FrameKind::Item => {
                if let FrameKind::List { items, .. } = &mut parent.kind {
                    items.push(Item {
                        task: None,
                        blocks: frame.blocks,
                        lines,
                    });
                    Vec::new()
                } else {
                    frame.blocks
                }
            }
        };
        parent.blocks.extend(made);
    }
}

/// `blocks` in a [`Kind::Div`] when `align` centres or right-aligns them.
fn wrap(align: Align, blocks: Vec<Block>, lines: &Range<usize>) -> Vec<Block> {
    if matches!(align, Align::None | Align::Left) || blocks.is_empty() {
        return blocks;
    }
    vec![Block {
        kind: Kind::Div { align, blocks },
        lines: lines.clone(),
    }]
}

/// `t` without whitespace at either end.
fn trimmed(t: &Text) -> Text {
    let start = t.text.len() - t.text.trim_start().len();
    let end = t.text.trim_end().len().max(start);
    slice(t, start..end)
}

/// The part of `t` in `range`, its runs cut to it.
fn slice(t: &Text, range: Range<usize>) -> Text {
    let mut out = Text::default();
    for run in &t.runs {
        let a = run.range.start.max(range.start);
        let b = run.range.end.min(range.end);
        if a < b {
            out.push(&t.text[a..b], &run.style);
        }
    }
    out
}

/// A paragraph's content without whitespace at its ends or before a line
/// break; nothing when it holds only whitespace.
fn trim_inlines(mut inlines: Vec<Inline>) -> Vec<Inline> {
    for inline in inlines.iter_mut() {
        if let Inline::Text(t) = inline {
            if t.text.contains(" \n") {
                let mut out = Text::default();
                for run in &t.runs {
                    let s = t.text[run.range.clone()].replace(" \n", "\n");
                    out.push(&s, &run.style);
                }
                *t = out;
            }
        }
    }
    if let Some(Inline::Text(t)) = inlines.first_mut() {
        let start = t.text.len() - t.text.trim_start().len();
        *t = slice(t, start..t.text.len());
    }
    if let Some(Inline::Text(t)) = inlines.last_mut() {
        let end = t.text.trim_end().len();
        *t = slice(t, 0..end);
    }
    inlines.retain(|i| !matches!(i, Inline::Text(t) if t.is_empty()));
    let blank = inlines
        .iter()
        .all(|i| matches!(i, Inline::Text(t) if t.text.trim().is_empty()));
    if blank {
        inlines.clear();
    }
    inlines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_of_tolerant_html() {
        let toks: Vec<Tok> = tokenize(
            "<p align=center class='a b'>x &amp; y<br/><!-- c --><img src=\"a.svg\" width=112>\
             <script>if (a<b) {}</script></P>< not a tag <?xml?><a href=x",
        )
        .into_iter()
        .map(|(t, _)| t)
        .collect();
        assert_eq!(
            toks[0],
            Tok::Start {
                name: "p".into(),
                attrs: vec![
                    ("align".into(), "center".into()),
                    ("class".into(), "a b".into())
                ]
            }
        );
        assert_eq!(toks[1], Tok::Text("x &amp; y"));
        assert!(matches!(&toks[2], Tok::Start { name, .. } if name == "br"));
        assert_eq!(toks[3], Tok::Nothing);
        assert_eq!(toks[4].attr("width"), Some("112"));
        assert_eq!(toks[5], Tok::Nothing);
        assert_eq!(toks[6], Tok::End { name: "p".into() });
        assert_eq!(toks[7], Tok::Text("< not a tag "));
        assert_eq!(toks[8], Tok::Nothing);
        assert_eq!(toks[9].attr("href"), Some("x"));
        assert_eq!(toks.len(), 10);
    }

    #[test]
    fn entities() {
        assert_eq!(decode_entities("a &amp; b &lt;c&gt;"), "a & b <c>");
        assert_eq!(decode_entities("&#169; &#xA9; &copy; &middot;"), "© © © ·");
        assert_eq!(
            decode_entities("AT&T & &unknown; &#xZZ;"),
            "AT&T & &unknown; &#xZZ;"
        );
        assert_eq!(decode_entities("&nbsp;"), "\u{a0}");
    }

    #[test]
    fn dims() {
        assert_eq!(Dim::parse("112"), Some(Dim::Px(112.)));
        assert_eq!(Dim::parse(" 20px "), Some(Dim::Px(20.)));
        assert_eq!(Dim::parse("50%"), Some(Dim::Percent(50.)));
        assert_eq!(Dim::parse("auto"), None);
        assert_eq!(Dim::parse("0"), None);
    }

    use crate::blocks::{parse, Kind, Markdown, Style};

    /// The head of the repository's README.md, as it was when this was
    /// written.
    const README_HEAD: &str = r##"<p align="center">
  <img src="docs/img/marks/weep.svg" alt="WEEP" width="112" height="112">
</p>

<h1 align="center">WEEP</h1>

<p align="center"><strong>Fleet's shape, the IDEs' tools, native.</strong></p>

<p align="center">
  <img alt="100% Rust" src="https://img.shields.io/badge/100%25-Rust-2A7DEB?style=flat-square&logo=rust&logoColor=white">
  <img alt="MIT licensed" src="https://img.shields.io/badge/license-MIT-2b2b2b?style=flat-square">
  <a href="https://discord.gg/TeaYB7ArbJ"><img alt="Join the Discord" src="https://img.shields.io/badge/Discord-join-5865F2?style=flat-square&logo=discord&logoColor=white"></a>
</p>

<p align="center">
  <a href="#status">Status</a> ·
  <a href="#the-window">The window</a> ·
  <a href="https://weep.cc">Manual</a>
</p>

WEEP is a native code editor written in Rust.

## Status
"##;

    fn div(b: &Block) -> (&Align, &[Block]) {
        match &b.kind {
            Kind::Div { align, blocks } => (align, blocks),
            k => panic!("not a div: {k:?}"),
        }
    }

    fn inlines(b: &Block) -> &[Inline] {
        match &b.kind {
            Kind::Paragraph(p) => p,
            k => panic!("not a paragraph: {k:?}"),
        }
    }

    /// Every text of a document, at any depth.
    fn texts(md: &Markdown) -> Vec<String> {
        fn walk(blocks: &[Block], out: &mut Vec<String>) {
            for b in blocks {
                match &b.kind {
                    Kind::Heading { text, .. } => out.push(text.text.clone()),
                    Kind::Paragraph(p) => out.extend(p.iter().filter_map(|i| match i {
                        Inline::Text(t) => Some(t.text.clone()),
                        Inline::Image(_) => None,
                    })),
                    Kind::Code { text, .. } => out.push(text.clone()),
                    Kind::Quote(inner)
                    | Kind::Div { blocks: inner, .. }
                    | Kind::Details { blocks: inner, .. } => walk(inner, out),
                    Kind::List { items, .. } => {
                        for item in items {
                            walk(&item.blocks, out)
                        }
                    }
                    Kind::Table { head, rows, .. } => out.extend(
                        head.iter()
                            .chain(rows.iter().flatten())
                            .map(|t| t.text.clone()),
                    ),
                    Kind::Rule => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(&md.blocks, &mut out);
        out
    }

    #[test]
    fn the_readme_head() {
        let md = parse(README_HEAD);
        assert_eq!(md.blocks.len(), 7, "{:#?}", md.blocks);
        // The logo, centred, at its HTML size.
        let (align, inner) = div(&md.blocks[0]);
        assert_eq!(*align, Align::Center);
        assert_eq!(md.blocks[0].lines, 0..3);
        let [Inline::Image(logo)] = inlines(&inner[0]) else {
            panic!("{inner:?}")
        };
        assert_eq!(logo.src, "docs/img/marks/weep.svg");
        assert_eq!(logo.alt, "WEEP");
        assert_eq!(
            (logo.width, logo.height),
            (Some(Dim::Px(112.)), Some(Dim::Px(112.)))
        );
        // The heading, centred, with its anchor.
        let (align, inner) = div(&md.blocks[1]);
        assert_eq!(*align, Align::Center);
        assert_eq!(md.blocks[1].lines, 4..5);
        let Kind::Heading {
            level: 1,
            text,
            anchor,
        } = &inner[0].kind
        else {
            panic!("{inner:?}")
        };
        assert_eq!((text.text.as_str(), anchor.as_str()), ("WEEP", "weep"));
        // The tagline, bold.
        let (_, inner) = div(&md.blocks[2]);
        let [Inline::Text(t)] = inlines(&inner[0]) else {
            panic!()
        };
        assert_eq!(t.text, "Fleet's shape, the IDEs' tools, native.");
        assert!(t.runs.iter().all(|r| r.style.strong));
        // The badges: images with blanks between, one in a link.
        let (_, inner) = div(&md.blocks[3]);
        let images: Vec<&Image> = inlines(&inner[0])
            .iter()
            .filter_map(|i| match i {
                Inline::Image(img) => Some(img),
                Inline::Text(t) => {
                    assert!(t.text.trim().is_empty(), "{t:?}");
                    None
                }
            })
            .collect();
        assert_eq!(images.len(), 3);
        assert_eq!(images[0].alt, "100% Rust");
        assert!(images[0].src.contains("&logo=rust"), "{}", images[0].src);
        assert_eq!(images[1].link, None);
        assert_eq!(
            images[2].link.as_deref(),
            Some("https://discord.gg/TeaYB7ArbJ")
        );
        assert_eq!(md.blocks[3].lines, 8..13);
        // The links, one line of text.
        let (_, inner) = div(&md.blocks[4]);
        let [Inline::Text(t)] = inlines(&inner[0]) else {
            panic!()
        };
        assert_eq!(t.text, "Status · The window · Manual");
        let link_at = |needle: &str| {
            let at = t.text.find(needle).unwrap();
            let run = t.runs.iter().find(|r| r.range.contains(&at)).unwrap();
            run.style.link.clone()
        };
        assert_eq!(link_at("Status").as_deref(), Some("#status"));
        assert_eq!(link_at("window").as_deref(), Some("#the-window"));
        assert_eq!(link_at("·"), None);
        assert_eq!(inner[0].lines, 15..18);
        // Then Markdown as before, and the anchor a link names.
        assert!(matches!(md.blocks[5].kind, Kind::Paragraph(_)));
        assert_eq!(md.anchor_line("status"), Some(22));
        // No tag shows anywhere.
        assert!(
            texts(&md).iter().all(|t| !t.contains('<')),
            "{:?}",
            texts(&md)
        );
    }

    #[test]
    fn the_readme_itself_shows_no_tags() {
        let md = parse(include_str!("../../../README.md"));
        for t in texts(&md) {
            assert!(
                !t.contains("<p") && !t.contains("<img") && !t.contains("</a>"),
                "{t}"
            );
        }
    }

    #[test]
    fn inline_html_in_markdown() {
        let md = parse(
            "Press <kbd>Ctrl</kbd>+<kbd>P</kbd>, <b>bold</b> <i>it</i> <del>x</del><br>\
             H<sub>2</sub>O x<sup>2</sup> <a href=\"#a\">go</a> <span>sp</span>\
             <!-- hidden --> <img src=\"i.png\" alt=\"pic\" width=\"20\">\n",
        );
        let p = inlines(&md.blocks[0]);
        let Inline::Text(t) = &p[0] else { panic!() };
        assert_eq!(t.text, "Press Ctrl+P, bold it x\nH2O x2 go sp ");
        let style_of = |needle: &str| {
            let at = t.text.find(needle).unwrap();
            t.runs
                .iter()
                .find(|r| r.range.contains(&at))
                .unwrap()
                .style
                .clone()
        };
        assert!(style_of("Ctrl").code && !style_of("+").code);
        assert!(style_of("bold").strong && style_of("it").emphasis && style_of("x\n").strike);
        assert_eq!(style_of("go").link.as_deref(), Some("#a"));
        assert_eq!(style_of("sp"), Style::default());
        let Inline::Image(img) = &p[1] else { panic!() };
        assert_eq!((img.alt.as_str(), img.width), ("pic", Some(Dim::Px(20.))));
    }

    #[test]
    fn details_with_markdown_inside() {
        let md = parse(
            "<details>\n<summary>More <b>here</b></summary>\n\n- one\n- two\n\n**bold**\n\n</details>\n\nafter\n",
        );
        assert_eq!(md.blocks.len(), 2, "{:#?}", md.blocks);
        let Kind::Details {
            summary,
            open,
            blocks,
        } = &md.blocks[0].kind
        else {
            panic!("{:?}", md.blocks[0])
        };
        assert_eq!(summary.text, "More here");
        assert!(summary.runs.last().unwrap().style.strong);
        assert!(!open);
        assert!(matches!(blocks[0].kind, Kind::List { .. }));
        assert!(matches!(blocks[1].kind, Kind::Paragraph(_)));
        assert_eq!(md.blocks[0].lines, 0..9);
        assert_eq!(md.blocks[1].lines, 10..11);
        // A div left open takes the Markdown after it, centred.
        let md = parse("<div align=\"right\">\n\n# Title\n\ntext\n\n</div>\n");
        let (align, inner) = div(&md.blocks[0]);
        assert_eq!(*align, Align::Right);
        assert_eq!(inner.len(), 2);
        assert_eq!(md.anchor_line("title"), Some(2));
        // One never closed ends with the document.
        let md = parse("<details open><summary>S</summary>\n\ntext\n");
        let Kind::Details { open, blocks, .. } = &md.blocks[0].kind else {
            panic!()
        };
        assert!(open);
        assert_eq!(blocks.len(), 1);
    }

    #[test]
    fn pictures_pick_the_scheme() {
        let md = parse(
            "<picture>\n  <source media=\"(prefers-color-scheme: dark)\" srcset=\"d.png 1x, d2.png 2x\">\n  \
             <source media=\"(prefers-color-scheme: light)\" srcset=\"l.png\">\n  \
             <img alt=\"Logo\" src=\"f.png\">\n</picture>\n",
        );
        let Inline::Image(img) = &inlines(&md.blocks[0])[0] else {
            panic!("{:?}", md.blocks)
        };
        assert_eq!(img.source(true), Some("d.png"));
        assert_eq!(img.source(false), Some("l.png"));
        assert_eq!(img.alt, "Logo");
        let only_dark = Image {
            src: "x.png#gh-dark-mode-only".into(),
            ..Image::default()
        };
        assert_eq!(only_dark.source(false), None);
        assert!(only_dark.source(true).is_some());
    }

    #[test]
    fn block_tags_lists_quotes_pre_and_unknown() {
        let md = parse(
            "<blockquote>q</blockquote>\n\n<ol start=3><li>a<li>b</ol>\n\n\
             <pre>\nfn x() {\n    1 &lt; 2\n}\n</pre>\n\n<hr>\n\n<h3 id=x>Three</h3>\n\n\
             <custom-tag foo=bar>inner <u>text</u></custom-tag>\n\n<table><tr><th>A</th><td>1</td></tr></table>\n",
        );
        let kinds: Vec<&str> = md
            .blocks
            .iter()
            .map(|b| match &b.kind {
                Kind::Quote(_) => "quote",
                Kind::List {
                    start: Some(3),
                    items,
                    ..
                } if items.len() == 2 => "list",
                Kind::Code { text, .. } if text == "fn x() {\n    1 < 2\n}" => "code",
                Kind::Rule => "rule",
                Kind::Heading { level: 3, .. } => "h3",
                Kind::Paragraph(_) => "para",
                k => panic!("{k:?}"),
            })
            .collect();
        assert_eq!(
            kinds,
            ["quote", "list", "code", "rule", "h3", "para", "para"]
        );
        assert_eq!(texts(&md)[5], "inner text");
        assert_eq!(texts(&md)[6], "A 1");
    }
}
