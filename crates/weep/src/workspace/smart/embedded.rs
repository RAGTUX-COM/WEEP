//! HTML inside a Markdown file, told to the HTML language server (the
//! owner's request of 2026-12-21, after RustRover's documentation on a tag
//! in a README).
//!
//! A server knows files, not pieces of one. So the Markdown file's HTML is
//! a document of its own for it: the file's text with everything outside
//! its HTML layers blanked ([`masked`]: the line breaks kept, each char a
//! blank as long as it counts in the server's encoding), under a path
//! beside the file that no file has ([`path_of`]). A place in the one is
//! the same place in the other, so a position goes out and a range comes
//! back unchanged.
//!
//! Only on a question: the document opens (and its server starts, rule 4
//! of admission) the first time documentation is asked for inside the
//! HTML, never by opening a Markdown file. From then on it follows the
//! file's edits and closes with it. What the server publishes for it is
//! dropped (`is_embedded`): its problems are of a text no one wrote.
//!
//! Asked so far: hover (`textDocument/hover`, the documentation card).
//! Where the server has nothing to say and the place is a quoted path to
//! an image inside the workspace, the card is WEEP's own ([`image_card`]:
//! the file's name, its size in pixels and on disk, its type).

use super::*;

/// The end of an embedded document's name.
const SUFFIX: &str = ".weep-embedded.html";

/// How long a first question waits for a server that is still starting,
/// and how often it looks (estimates).
const READY_TRIES: usize = 40;
const READY_EVERY: Duration = Duration::from_millis(150);

/// The path a file's HTML is told to a server under: beside the file, so
/// what the server resolves from the document's folder is the file's.
pub(super) fn path_of(host: &Path) -> PathBuf {
    let mut name = host.file_name().unwrap_or_default().to_os_string();
    name.push(SUFFIX);
    host.with_file_name(name)
}

/// Whether `path` is an embedded document's, no file of the user's.
pub(super) fn is_embedded(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with(SUFFIX))
}

/// `text` with every char outside `ranges` (bytes, sorted) a blank: a line
/// break stays, any other char becomes as many spaces as it has units in
/// `enc`, so each line's columns are the server's of the original.
pub(super) fn masked(text: &str, ranges: &[Range<usize>], enc: Encoding) -> String {
    let mut out = String::with_capacity(text.len());
    let mut next = 0;
    for (at, c) in text.char_indices() {
        while next < ranges.len() && ranges[next].end <= at {
            next += 1;
        }
        let kept = ranges.get(next).is_some_and(|r| r.start <= at);
        if kept || c == '\n' || c == '\r' {
            out.push(c);
            continue;
        }
        let units = match enc {
            Encoding::Utf8 => c.len_utf8(),
            Encoding::Utf16 => c.len_utf16(),
            Encoding::Utf32 => 1,
        };
        out.extend(std::iter::repeat_n(' ', units));
    }
    out
}

/// The image types a card is made for, by extension.
const IMAGES: [&str; 9] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "avif", "svg",
];

/// The quoted text around the char `offset` on its line: an attribute's
/// value. None outside quotes.
fn quoted_at(text: &str, offset: usize) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let offset = offset.min(chars.len());
    let stop = |c: &char| matches!(c, '"' | '\'' | '\n');
    let start = chars[..offset].iter().rposition(stop)?;
    let end = offset + chars[offset..].iter().position(stop)?;
    let quote = chars[start];
    (quote != '\n' && chars[end] == quote).then(|| chars[start + 1..end].iter().collect())
}

/// A file's size as words.
fn size_words(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.1} kB", bytes as f64 / 1024.),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.),
    }
}

/// The card for `value`, a path written in `host`: Markdown lines naming
/// the image it is, when that is an image file under `root`. Nothing for
/// an address, a file elsewhere or one that is no image.
pub(super) fn image_card(root: &Path, host: &Path, value: &str) -> Option<String> {
    let value = value.split(['?', '#']).next()?.trim();
    if value.is_empty() || value.contains("://") {
        return None;
    }
    let extension = Path::new(value).extension()?.to_str()?.to_ascii_lowercase();
    if !IMAGES.contains(&extension.as_str()) {
        return None;
    }
    let joined = match value.strip_prefix('/') {
        Some(from_root) => root.join(from_root),
        None => host.parent()?.join(value),
    };
    // Links and `..` resolved: only a file of the workspace's.
    let path = std::fs::canonicalize(joined).ok()?;
    let root = std::fs::canonicalize(root).ok()?;
    let bytes = std::fs::metadata(&path).ok().filter(|m| m.is_file())?.len();
    let shown = path.strip_prefix(&root).ok()?;
    let mut card = format!("**{}**\n\n", shown.display());
    if let Ok(size) = imagesize::size(&path) {
        card.push_str(&format!("{}×{} px, ", size.width, size.height));
    }
    card.push_str(&format!(
        "{}\n\nType: {}",
        size_words(bytes),
        extension.to_uppercase()
    ));
    Some(card)
}

/// A card's lines under a title and a rule: what the documentation is of
/// (the tag's name, the image's path), as the IDEs head theirs.
fn titled(title: &str, mut lines: Vec<weep_lsp::markup::Line>) -> Vec<weep_lsp::markup::Line> {
    use weep_lsp::markup::Line;
    let title = title.trim();
    if lines.is_empty() || title.is_empty() || title.contains('\n') || title.chars().count() > 80 {
        return lines;
    }
    let head = [
        Line {
            text: title.to_string(),
            title: true,
            ..Line::default()
        },
        Line {
            separator: true,
            ..Line::default()
        },
    ];
    lines.splice(0..0, head);
    lines
}

/// A server's documentation as the card's lines. `name` is the text it
/// is of (the hover's range), a title when it is one short word. Where
/// the answer links a page WEEP has MDN's text of (`weep_lsp::mdn`), that
/// text with its attribution, always under a title; else the server's
/// own, under one only with `headed`.
pub(super) fn documented(
    markdown: &str,
    name: Option<&str>,
    headed: bool,
) -> Vec<weep_lsp::markup::Line> {
    let word =
        |n: &&str| !n.is_empty() && n.chars().count() <= 40 && !n.contains(char::is_whitespace);
    let name = name.map(str::trim).filter(word);
    match weep_lsp::mdn::element_card(markdown, name) {
        Some(card) => {
            let lines = weep_lsp::markup::lines(&card);
            match name {
                Some(name) => titled(name, lines),
                None => lines,
            }
        }
        None => {
            let lines = weep_lsp::markup::lines(markdown);
            match name.filter(|_| headed) {
                Some(name) => titled(name, lines),
                None => lines,
            }
        }
    }
}

/// The text of an open document's char range, when it is short.
pub(super) fn range_text(buffer: &weep_text::Buffer, range: &Range<usize>) -> Option<String> {
    (range.len() <= 40).then(|| {
        buffer
            .text()
            .chars()
            .skip(range.start)
            .take(range.len())
            .collect()
    })
}

/// An image's card as lines: its first line, the path, is the title.
fn image_lines(card: &str) -> Vec<weep_lsp::markup::Line> {
    let mut lines = weep_lsp::markup::lines(card);
    if lines.is_empty() {
        return lines;
    }
    let path = lines.remove(0).text;
    while lines.first().is_some_and(|l| l.text.is_empty() && !l.code) {
        lines.remove(0);
    }
    titled(&path, lines)
}

impl Workspace {
    /// The HTML of `doc` (a Markdown file): its HTML layers' bytes, in
    /// order, when the char `offset` is in one; none anywhere else.
    fn embedded_html(
        doc: &Entity<Document>,
        offset: usize,
        cx: &mut Context<Self>,
    ) -> Option<Vec<Range<usize>>> {
        doc.update(cx, |d, _| {
            if d.language != Some(weep_syntax::Language::Markdown) {
                return None;
            }
            let byte = d.buffer.char_to_byte(offset.min(d.buffer.len_chars()));
            let tree = d.edited_tree()?;
            if tree.language_at(byte) != weep_syntax::Language::Html {
                return None;
            }
            Some(Self::html_ranges(tree))
        })
    }

    fn html_ranges(tree: &weep_syntax::SyntaxTree) -> Vec<Range<usize>> {
        let mut ranges: Vec<Range<usize>> = tree
            .layers()
            .iter()
            .filter(|l| l.language() == weep_syntax::Language::Html)
            .flat_map(|l| l.ranges().iter().cloned())
            .collect();
        ranges.sort_by_key(|r| (r.start, r.end));
        ranges
    }

    /// Gives the servers of `host`'s embedded document its text as it is
    /// now: opened where it is not, changed where it is older. With
    /// `start`, its servers are started first. The servers that have it.
    fn embedded_sync(
        &mut self,
        doc: &Entity<Document>,
        host: &Path,
        start: bool,
        cx: &mut Context<Self>,
    ) -> Vec<usize> {
        let path = path_of(host);
        let servers = if start {
            self.ensure_servers(&path, cx)
        } else {
            self.servers_on(&path)
        };
        let Some(uri) = weep_lsp::uri(&path) else {
            return Vec::new();
        };
        let Some((text, ranges, buffer_version)) = doc.update(cx, |d, _| {
            let ranges = Self::html_ranges(d.edited_tree()?);
            Some((d.buffer.text(), ranges, d.buffer.version()))
        }) else {
            return Vec::new();
        };
        for &ix in &servers {
            let server = &mut self.smart.servers[ix];
            let enc = server.client.encoding();
            let incremental = incremental(server.client.capabilities());
            match server.open.get_mut(&path) {
                Some(synced) => {
                    if synced.buffer_version == buffer_version {
                        continue;
                    }
                    let params = synced.change(
                        Some(uri.clone()),
                        masked(&text, &ranges, enc),
                        buffer_version,
                        incremental.then_some(enc),
                        &mut self.smart.versions,
                    );
                    if let Some(params) = params {
                        server.client.notify::<DidChangeTextDocument>(params);
                    }
                }
                None => {
                    let version = self.smart.versions.advance();
                    let text = masked(&text, &ranges, enc);
                    server
                        .client
                        .notify::<DidOpenTextDocument>(lsp::DidOpenTextDocumentParams {
                            text_document: lsp::TextDocumentItem {
                                uri: uri.clone(),
                                language_id: weep_lsp::language_id(&path).to_string(),
                                version,
                                text: text.clone(),
                            },
                        });
                    server.open.insert(
                        path.clone(),
                        Synced {
                            opened: version,
                            version,
                            buffer_version,
                            text,
                        },
                    );
                }
            }
        }
        servers
    }

    /// The host's text changed: its embedded document, where one is open,
    /// follows.
    pub(super) fn embedded_changed(&mut self, doc: &Entity<Document>, cx: &mut Context<Self>) {
        let Some(host) = doc.read(cx).path.clone() else {
            return;
        };
        if !self.servers_on(&path_of(&host)).is_empty() {
            self.embedded_sync(doc, &host, false, cx);
        }
    }

    /// Documentation asked for at `offset` (the caret's, with none) of an
    /// editor: when that is HTML inside a Markdown file, the HTML server
    /// is asked about the embedded document and the card is its answer.
    /// Whether the question was taken.
    pub(super) fn embedded_hover(
        &mut self,
        editor: &Entity<EditorView>,
        offset: Option<usize>,
        mouse: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(host) = editor.read(cx).path(cx) else {
            return false;
        };
        let anchor = offset.unwrap_or_else(|| editor.update(cx, |e, cx| e.caret(cx)));
        let doc = editor.read(cx).document.clone();
        if Self::embedded_html(&doc, anchor, cx).is_none() {
            return false;
        }
        if self.embedded_sync(&doc, &host, true, cx).is_empty() {
            // No HTML server on this machine: an image's card still,
            // else the file's own answer.
            let text = doc.read(cx).buffer.text();
            let card =
                quoted_at(&text, anchor).and_then(|value| image_card(&self.root, &host, &value));
            let Some(card) = card else { return false };
            let lines = image_lines(&card);
            editor.update(cx, |e, cx| e.show_hover(lines, anchor, None, mouse, cx));
            return true;
        }
        self.embedded_ask_hover(editor.clone(), host, anchor, mouse, READY_TRIES, cx);
        true
    }

    /// Asks the first server of the embedded document that is ready; one
    /// still starting is looked at again a little later, `tries` times.
    fn embedded_ask_hover(
        &mut self,
        editor: Entity<EditorView>,
        host: PathBuf,
        anchor: usize,
        mouse: bool,
        tries: usize,
        cx: &mut Context<Self>,
    ) {
        let doc = editor.read(cx).document.clone();
        // The text may have changed while a server started.
        let servers = self.embedded_sync(&doc, &host, false, cx);
        let Some(&server) = servers.first() else {
            return;
        };
        if !self.smart.servers[server].ready {
            if tries == 0 {
                return;
            }
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(READY_EVERY).await;
                let _ = this.update(cx, |this, cx| {
                    this.embedded_ask_hover(editor, host, anchor, mouse, tries - 1, cx);
                });
            })
            .detach();
            return;
        }
        let Some(uri) = weep_lsp::uri(&path_of(&host)) else {
            return;
        };
        let host = host.clone();
        let enc = self.encoding_of(server);
        let (position, version) = {
            let d = doc.read(cx);
            (sent(&d.buffer, anchor, enc), d.buffer.version())
        };
        let params = lsp::HoverParams {
            text_document_position_params: lsp::TextDocumentPositionParams {
                text_document: lsp::TextDocumentIdentifier { uri },
                position,
            },
            work_done_progress_params: no_progress(),
        };
        self.request::<HoverRequest>(server, params, move |this, result, cx| {
            let hover = result
                .ok()
                .and_then(|v| serde_json::from_value::<Option<lsp::Hover>>(v).ok())
                .flatten();
            let enc = this.encoding_of(server);
            let buffer_now = editor.read(cx).document.read(cx).buffer.version();
            // An answer about a text since edited says nothing.
            let (lines, range) = match hover.filter(|_| buffer_now == version) {
                Some(h) => {
                    let buffer = &editor.read(cx).document.read(cx).buffer;
                    let range = h.range.map(|r| received(buffer, r, enc));
                    // Headed by what it is of: the tag's or attribute's name.
                    let name = range.as_ref().and_then(|r| range_text(buffer, r));
                    let markdown = weep_lsp::markup::hover_markdown(&h);
                    (documented(&markdown, name.as_deref(), true), range)
                }
                None => (Vec::new(), None),
            };
            // Nothing from the server: an image's path under the pointer.
            let lines = if lines.is_empty() && buffer_now == version {
                let text = editor.read(cx).document.read(cx).buffer.text();
                quoted_at(&text, anchor)
                    .and_then(|value| image_card(&this.root, &host, &value))
                    .map(|card| image_lines(&card))
                    .unwrap_or_default()
            } else {
                lines
            };
            editor.update(cx, |e, cx| e.show_hover(lines, anchor, range, mouse, cx));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_embedded_document_is_beside_its_file_and_an_html_file() {
        let path = path_of(Path::new("/w/docs/README.md"));
        assert_eq!(path, Path::new("/w/docs/README.md.weep-embedded.html"));
        assert!(is_embedded(&path) && !is_embedded(Path::new("/w/docs/README.md")));
        assert!(!is_embedded(Path::new("/w/index.html")));
        assert_eq!(weep_lang::of_path(&path).map(|l| l.id), Some("html"));
    }

    #[test]
    fn a_quoted_image_path_in_the_workspace_has_a_card() {
        let text = "<img src=\"assets/logo.png\" alt='x y'>\n<p>no \"\nquote</p>";
        assert_eq!(quoted_at(text, 12).as_deref(), Some("assets/logo.png"));
        assert_eq!(quoted_at(text, 33).as_deref(), Some("x y"));
        assert_eq!(quoted_at(text, 2), None);
        // A quote on another line closes nothing.
        assert_eq!(quoted_at(text, text.chars().count() - 3), None);
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("assets")).unwrap();
        // A 1×1 PNG's header is enough for its size.
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
        png.extend(b"IHDR");
        png.extend([0, 0, 0, 16, 0, 0, 0, 16, 8, 6, 0, 0, 0]);
        std::fs::write(root.join("assets/logo.png"), &png).unwrap();
        std::fs::write(root.join("notes.txt"), "x").unwrap();
        let host = root.join("README.md");
        let card = image_card(root, &host, "assets/logo.png?raw=1").unwrap();
        assert!(
            card.contains("assets/logo.png") && card.contains("16×16 px"),
            "{card}"
        );
        assert!(
            card.contains("29 B") && card.contains("Type: PNG"),
            "{card}"
        );
        assert!(image_card(root, &host, "/assets/logo.png").is_some());
        assert_eq!(image_card(root, &host, "notes.txt"), None);
        assert_eq!(image_card(root, &host, "missing.png"), None);
        assert_eq!(image_card(root, &host, "https://example.com/a.png"), None);
        // A file outside the workspace is not looked at.
        let inner = root.join("assets");
        assert_eq!(
            image_card(&inner, &inner.join("a.md"), "../assets/../notes.png"),
            None
        );
        assert_eq!(
            image_card(&inner, &root.join("README.md"), "assets/logo.png")
                .map(|c| c.contains("logo.png")),
            Some(true)
        );
    }

    #[test]
    fn a_card_is_headed_by_what_it_is_of() {
        let server = "The h1 element represents a section heading.\n\n\
            ![Baseline icon](data:image/svg+xml;base64,AAAA) _Widely available_\n\n\
            [MDN Reference](https://developer.mozilla.org/docs/Web/HTML/Reference/Elements/Heading_Elements)";
        // An address no page of MDN's is kept for: the server's own text.
        let lines = documented(
            &server.replace("Heading_Elements", "x-none"),
            Some("h1"),
            true,
        );
        let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "h1",
                "",
                "The h1 element represents a section heading.",
                "",
                "Widely available",
                "",
                "MDN Reference"
            ]
        );
        assert!(lines[0].title && lines[1].separator);
        assert!(lines[6]
            .link
            .as_deref()
            .is_some_and(|u| u.starts_with("https://developer.mozilla.org/")));
        // Nothing said: no title alone.
        assert!(titled("h1", Vec::new()).is_empty());
        let image = image_lines("**assets/logo.png**\n\n16×16 px, 29 B\n\nType: PNG");
        assert_eq!(image[0].text, "assets/logo.png");
        assert!(image[0].title && image[1].separator);
        assert_eq!(image[2].text, "16×16 px, 29 B");
    }

    #[test]
    fn an_elements_card_is_mdns_text_under_its_tag() {
        let server = "The h1 element represents a section heading.\n\n\
            ![Baseline icon](data:image/svg+xml;base64,AAAA) _Widely available (Baseline since 2015)_\n\n\
            [MDN Reference](https://developer.mozilla.org/docs/Web/HTML/Reference/Elements/Heading_Elements)";
        // In an HTML file too, where the server's own text has no title.
        for headed in [true, false] {
            let lines = documented(server, Some("h1"), headed);
            assert!(lines[0].title && lines[0].text == "h1" && lines[1].separator);
            assert_eq!(lines[2].text, "Widely available (Baseline since 2015)");
            let prose = &lines[4];
            assert!(prose
                .text
                .starts_with("The <h1> to <h6> HTML ↗ elements represent six levels"));
            assert!(
                prose.runs.iter().any(|r| r.code) && prose.runs.iter().any(|r| r.link.is_some())
            );
            let by = &lines[lines.len() - 3];
            assert_eq!(by.text, "By Mozilla Contributors ↗, CC BY-SA 2.5 ↗");
            assert_eq!(by.runs.len(), 2);
            let page = lines.last().unwrap();
            assert_eq!(page.text, "h1 on developer.mozilla.org");
            assert!(page
                .link
                .as_deref()
                .is_some_and(|u| u.ends_with("/Heading_Elements")));
        }
        // A range of several words is no name.
        assert!(!documented("plain", Some("two words"), true)[0].title);
        assert!(!documented("plain", Some("word"), false)[0].title);
    }

    #[test]
    fn masking_keeps_every_place() {
        let text = "# Tïtle 😀\n\n<h1 align=\"center\">WEEP</h1>\ntext\r\n<p>é</p>\n";
        let h1 = text.find("<h1").unwrap()..text.find("\ntext").unwrap();
        let p = text.find("<p>").unwrap()..text.len() - 1;
        let ranges = [h1.clone(), p.clone()];
        // UTF-16: `ï` one blank, the emoji two; the lines as long as before.
        let m = masked(text, &ranges, Encoding::Utf16);
        let lines: Vec<&str> = m.split('\n').collect();
        assert_eq!(lines[0], " ".repeat("# Tïtle 😀".encode_utf16().count()));
        assert_eq!(lines[2], "<h1 align=\"center\">WEEP</h1>");
        assert_eq!(lines[3], "    \r");
        assert_eq!(lines[4], "<p>é</p>");
        assert_eq!(m.split('\n').count(), text.split('\n').count());
        // The same position either way.
        let at = text[..h1.start + 1].chars().count();
        for enc in [Encoding::Utf8, Encoding::Utf16, Encoding::Utf32] {
            let m = masked(text, &ranges, enc);
            assert_eq!(
                weep_lsp::position_of(&m, m[..m.find("<h1").unwrap() + 1].chars().count(), enc),
                weep_lsp::position_of(text, at, enc),
                "{enc:?}"
            );
        }
        // Nothing kept: blanks and line breaks alone.
        assert!(masked("ab\ncd", &[], Encoding::Utf8)
            .chars()
            .all(|c| c == ' ' || c == '\n'));
    }
}
