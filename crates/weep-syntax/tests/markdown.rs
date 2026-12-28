//! A Markdown file's source in the editor: its inlines, fences and HTML as
//! layers, the colours on Fleet's keys (`docs/fleet-probe.md`, "Markdown's
//! source: colours and folds"), its folds,
//! and edits moving them.

use weep_syntax::{Highlighter, InputEdit, Language, Point, SyntaxTree};

const LINK: &str = "link+link.always.visible+markup.italic";
const BRACKET: &str = "weep.markup.link.bracket";

const DOC: &str = "# Title with **bold**

Text with **bold**, __bold__, *italic*, _italic_, ***both***, **bold *in* it**,
~~struck~~ and `code`.

A [GPUI](https://gpui.rs \"GPUI\") link, ![logo](img/logo.png), [Fleet][fleet],
[fleet], <https://weep.cc>, <me@weep.cc> and https://example.com/a_(b). Done.

[fleet]: https://www.jetbrains.com/fleet/ \"Fleet\"

<p align=\"center\">
  <img src=\"logo.svg\" alt=\"WEEP\">
</p>

Inline <kbd>Ctrl</kbd> and &amp; \\* escaped.

<details>
<summary>More</summary>

Hidden *text*.

</details>

## Code

```rust
fn main() {
    let s = \"a\";
}
```

```sh
echo hi
```

- one
- two
  - nested

> quote *it*
> more

Setext
======

Under it.

Two
---

Last.
";

fn tree(text: &str) -> SyntaxTree {
    SyntaxTree::parse(Language::Markdown, text).unwrap()
}

/// The keys of the spans over the `nth` (from 0) `needle` of `text`.
fn keys_at(text: &str, needle: &str, nth: usize) -> Vec<&'static str> {
    let at = text
        .match_indices(needle)
        .nth(nth)
        .unwrap_or_else(|| panic!("{needle}"))
        .0;
    let tree = tree(text);
    let spans = Highlighter::new().highlight_tree(&tree, text, 0..text.len());
    spans
        .iter()
        .filter(|s| s.range.start < at + needle.len() && at < s.range.end)
        .map(|s| s.attribute)
        .collect()
}

fn keys(needle: &str) -> Vec<&'static str> {
    keys_at(DOC, needle, 0)
}

/// The text of every span of `key` in `text`.
fn texts_of<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    let tree = tree(text);
    Highlighter::new()
        .highlight_tree(&tree, text, 0..text.len())
        .into_iter()
        .filter(|s| s.attribute == key)
        .map(|s| &text[s.range])
        .collect()
}

#[test]
fn emphasis_is_bold_italic_and_both() {
    assert_eq!(keys_at(DOC, "bold", 1), ["markup.bold"]);
    assert_eq!(keys_at(DOC, "bold", 2), ["markup.bold"]);
    assert_eq!(keys_at(DOC, "italic", 0), ["markup.italic"]);
    assert_eq!(keys_at(DOC, "italic", 1), ["markup.italic"]);
    assert_eq!(keys("both"), ["markup.italic+markup.bold"]);
    assert_eq!(keys("in*")[0], "markup.bold+markup.italic");
    // The marks in Fleet's colour of marks, in their emphasis' face.
    assert_eq!(keys_at(DOC, "**", 2), ["markup.bold+keyword"]);
    assert_eq!(keys("_italic")[0], "markup.italic+keyword");
    assert_eq!(keys("struck"), ["weep.markup.strikethrough"]);
    assert_eq!(keys("~~"), ["weep.markup.strikethrough+keyword"]);
    // A code span: its text the code block's colour, its backticks the
    // text's.
    assert_eq!(keys("code"), ["weep.markup.code.span"]);
    assert_eq!(keys("`code")[0], "weep.markup.code.span+punctuation");
}

#[test]
fn headings_are_fleets_and_hold_emphasis() {
    assert_eq!(keys("# Title"), ["keyword", "markup.heading"]);
    assert_eq!(keys("Title"), ["markup.heading"]);
    assert_eq!(
        keys_at(DOC, "bold", 0),
        ["markup.heading+markup.bold"],
        "bold inside a heading keeps the heading's colour"
    );
    assert_eq!(keys("## Code")[0], "keyword");
    assert_eq!(keys("Setext\n"), ["markup.heading"]);
    assert_eq!(keys("======"), ["keyword"]);
    assert_eq!(keys("---\n"), ["keyword"]);
}

#[test]
fn links_are_underlined_italics_with_their_brackets_apart() {
    assert_eq!(keys("[GPUI]"), [LINK]);
    assert_eq!(keys("(https://gpui.rs"), [BRACKET, LINK]);
    assert_eq!(keys("https://gpui.rs"), [LINK]);
    assert_eq!(keys("\"GPUI\""), ["string"]);
    assert_eq!(keys(") link"), [BRACKET]);
    // An image as a link.
    assert_eq!(keys("![logo]"), [LINK]);
    assert_eq!(keys("img/logo.png"), [LINK]);
    // References, full and short, and the definition.
    assert_eq!(keys("[Fleet][fleet]"), [LINK]);
    assert_eq!(keys_at(DOC, "[fleet]", 1), [LINK]);
    assert_eq!(keys("[fleet]:"), [LINK]);
    assert_eq!(keys("https://www.jetbrains.com/fleet/"), [LINK]);
    assert_eq!(keys("\"Fleet\""), ["string"]);
    // Autolinks: the address a link's, the angle brackets the
    // parentheses'.
    assert_eq!(keys("<https")[0], BRACKET);
    assert_eq!(keys("https://weep.cc"), [LINK]);
    assert_eq!(keys("me@weep.cc"), [LINK]);
    // A bare address (GFM's extension), its trailing `.` the sentence's.
    assert!(texts_of(DOC, LINK).contains(&"https://example.com/a_(b)"));
}

#[test]
fn html_is_htmls_and_entities_and_escapes_fleets() {
    assert_eq!(
        keys("<p align"),
        ["tag.html", "tagName.html", "attributeName.html"]
    );
    assert_eq!(keys("\"center\""), ["attributeValue.html"]);
    assert_eq!(keys("img src"), ["tagName.html", "attributeName.html"]);
    // An inline tag, and an end tag far from its start: a paragraph's
    // tags are one HTML text, as are the HTML blocks.
    assert_eq!(keys_at(DOC, "kbd", 0), ["tagName.html"]);
    assert_eq!(keys_at(DOC, "kbd", 1), ["tagName.html"]);
    assert_eq!(keys_at(DOC, "details", 1), ["tagName.html"]);
    assert_eq!(keys_at(DOC, "summary", 1), ["tagName.html"]);
    // The text between tags is the editor's.
    assert_eq!(keys("Ctrl"), Vec::<&str>::new());
    assert_eq!(keys("More"), Vec::<&str>::new());
    assert_eq!(keys("&amp;"), ["entityReference.html"]);
    assert_eq!(keys("\\*"), ["string.escape"]);
}

#[test]
fn a_fence_is_its_languages() {
    assert_eq!(keys("fn "), ["keyword"]);
    assert_eq!(keys("main"), ["identifier.function.call"]);
    assert_eq!(keys("\"a\""), ["string"]);
    // The code's plain text is the editor's, not the code block's colour.
    assert_eq!(keys(" s "), Vec::<&str>::new());
    // The info string as Fleet paints it, the fences the text's colour.
    assert_eq!(keys("rust"), ["markup.heading"]);
    assert_eq!(keys("```rust"), ["punctuation", "markup.heading"]);
    assert_eq!(keys("echo hi"), ["identifier.function.call"]);
    // A language WEEP has no grammar for stays the code block's colour.
    let other = "```brainfuck\n+++\n```\n";
    assert_eq!(keys_at(other, "+++", 0), ["markup.code.block"]);
    // A quote's text, as Fleet paints it, its marks Fleet's marks'.
    assert_eq!(keys("quote "), ["markup.code.block"]);
    assert_eq!(keys_at(DOC, "it*", 1)[0], "markup.code.block+markup.italic");
    assert_eq!(keys("> more"), ["keyword", "markup.code.block"]);
    assert_eq!(keys("- one"), ["keyword"]);
}

#[test]
fn every_fence_names_its_layer() {
    for (info, want) in [
        ("rust", Some(Language::Rust)),
        ("rs", Some(Language::Rust)),
        ("toml", Some(Language::Toml)),
        ("json", Some(Language::Json)),
        ("jsonc", Some(Language::Json)),
        ("js", Some(Language::JavaScript)),
        ("javascript", Some(Language::JavaScript)),
        ("ts", Some(Language::TypeScript)),
        ("tsx", Some(Language::Tsx)),
        ("py", Some(Language::Python)),
        ("python", Some(Language::Python)),
        ("c", Some(Language::C)),
        ("c++", Some(Language::Cpp)),
        ("cpp", Some(Language::Cpp)),
        ("hpp", Some(Language::Cpp)),
        ("html", Some(Language::Html)),
        ("css", Some(Language::Css)),
        ("scss", Some(Language::Scss)),
        ("sql", Some(Language::Sql)),
        ("cs", Some(Language::CSharp)),
        ("f#", Some(Language::FSharp)),
        ("vue", Some(Language::Vue)),
        ("md", Some(Language::Markdown)),
        ("Rust", Some(Language::Rust)),
        ("rust,ignore", Some(Language::Rust)),
        ("sh", Some(Language::Bash)),
        ("zsh", Some(Language::Bash)),
        ("yaml", Some(Language::Yaml)),
        ("yml", Some(Language::Yaml)),
        ("text", None),
    ] {
        let text = format!("```{info}\nx\n```\n");
        let tree = tree(&text);
        let fence = tree
            .layers()
            .iter()
            .find(|l| l.language() != Language::MarkdownInline)
            .map(|l| l.language());
        assert_eq!(fence, want, "```{info}");
        // (A Markdown fence's text is its own inline layer's.)
        if want.is_some_and(|l| l != Language::Markdown) {
            assert_eq!(
                tree.language_at(text.find("\nx").unwrap() + 1),
                want.unwrap()
            );
        }
    }
}

#[test]
fn the_caret_is_in_the_layers_language() {
    let t = tree(DOC);
    let at = |needle: &str| t.language_at(DOC.find(needle).unwrap());
    assert_eq!(at("let s"), Language::Rust);
    assert_eq!(at("align"), Language::Html);
    assert_eq!(at("italic*"), Language::MarkdownInline);
    assert_eq!(at("echo"), Language::Bash);
    let other = "```brainfuck\n+++\n```\n";
    assert_eq!(tree(other).language_at(14), Language::Markdown);
    // A paragraph's comment marks are Markdown's.
    assert_eq!(
        Language::MarkdownInline.block_comment(),
        Some(("<!--", "-->"))
    );
    assert_eq!(Language::MarkdownInline.display_name(), "Markdown");
    // A fence's brackets pair by its grammar.
    let open = DOC.find("{\n    let").unwrap();
    let close = DOC.find("}\n```").unwrap();
    assert_eq!(t.matching_bracket(open), Some((open, close)));
    // A fence's excerpt reports no syntax errors; the headings are the
    // file's symbols, not the fence's function.
    let broken = "# A\n\n```rust\nfn (\n```\n";
    assert!(tree(broken).problems().is_empty());
    let names: Vec<String> = tree(DOC).symbols(DOC).into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["Title with **bold**", "Code", "Setext", "Two"]);
}

/// The folds' rows (1-based, as the editor's gutter numbers them).
fn rows(text: &str) -> Vec<(usize, usize)> {
    tree(text)
        .folds(text)
        .iter()
        .map(|f| (f.start_row + 1, f.end_row + 1))
        .collect()
}

#[test]
fn sections_fold_to_the_next_heading_of_their_level() {
    let text = "# One\n\na\n\n## Two\n\nb\n\n### Three\n\nc\n\n## Four\n\nd\n\n# Five\n\ne\n\n\n";
    assert_eq!(
        rows(text),
        [(1, 15), (5, 11), (9, 11), (13, 15), (17, 19)],
        "nested sections fold inside, trailing blank lines left out"
    );
    // Setext headings end and start sections too.
    let text = "# A\n\na\n\nB\n=\n\nb\n\nC\n-\n\nc\n";
    assert_eq!(rows(text), [(1, 3), (5, 13), (10, 13)]);
    // The folded text runs from the end of the heading's line.
    let t = tree(text);
    let fold = &t.folds(text)[0];
    assert_eq!(&text[fold.inner.clone()], "\n\na");
}

#[test]
fn fences_html_lists_and_quotes_fold() {
    let folds = rows(DOC);
    let row = |needle: &str| DOC[..DOC.find(needle).unwrap()].matches('\n').count() + 1;
    for (start, end) in [
        (row("<p align"), row("</p>")),
        // `<details>` folds as its element, over the Markdown inside.
        (row("<details>"), row("</details>")),
        (row("```rust"), row("```\n\n```sh")),
        (row("fn main"), row("}\n```")),
        (row("```sh"), row("```\n\n- one")),
        (row("- one"), row("  - nested")),
        (row("> quote"), row("> more")),
        (row("Setext"), row("Last.")),
        (row("Two\n---"), row("Last.")),
    ] {
        assert!(folds.contains(&(start, end)), "{start}-{end} in {folds:?}");
    }
    // One fold a row.
    let mut starts: Vec<usize> = folds.iter().map(|f| f.0).collect();
    starts.dedup();
    assert_eq!(starts.len(), folds.len());
}

fn point(text: &str, byte: usize) -> Point {
    let before = &text[..byte];
    let row = before.matches('\n').count();
    let column = byte - before.rfind('\n').map_or(0, |n| n + 1);
    Point { row, column }
}

/// Replaces `start..end` of `text` with `new`, telling `tree`.
fn edit(tree: &mut SyntaxTree, text: &mut String, start: usize, end: usize, new: &str) {
    let edit = InputEdit {
        start_byte: start,
        old_end_byte: end,
        new_end_byte: start + new.len(),
        start_position: point(text, start),
        old_end_position: point(text, end),
        new_end_position: Point { row: 0, column: 0 },
    };
    text.replace_range(start..end, new);
    let edit = InputEdit {
        new_end_position: point(text, start + new.len()),
        ..edit
    };
    tree.edit(&edit);
    tree.reparse_source(text.as_str());
}

#[test]
fn edits_move_layers_and_folds() {
    let mut text = DOC.to_string();
    let mut t = tree(&text);
    let rust = |t: &SyntaxTree| {
        t.layers()
            .iter()
            .find(|l| l.language() == Language::Rust)
            .map(|l| l.ranges().to_vec())
    };
    let before = rust(&t).unwrap();
    // A line typed inside the fence: the layer grows, its new code is
    // coloured, and it stays one range.
    let at = text.find("}\n```").unwrap();
    edit(&mut t, &mut text, at, at, "    loop {}\n");
    let after = rust(&t).unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].start, before[0].start);
    assert_eq!(after[0].end, before[0].end + "    loop {}\n".len());
    let spans = Highlighter::new().highlight_tree(&t, text.as_str(), 0..text.len());
    let loop_at = text.find("loop").unwrap();
    assert!(spans
        .iter()
        .any(|s| s.range.start == loop_at && s.attribute == "keyword"));
    // The fence's language changed: another layer.
    let at = text.find("```rust").unwrap() + 3;
    edit(&mut t, &mut text, at, at + 4, "toml");
    assert!(rust(&t).is_none());
    assert!(t.layers().iter().any(|l| l.language() == Language::Toml));
    // A heading typed above the code: the `## Code` section now ends
    // before it, a section of its own begins.
    let at = text.find("```sh").unwrap();
    edit(&mut t, &mut text, at, at, "## New\n\n");
    let fresh = tree(&text);
    assert_eq!(t.folds(&text), fresh.folds(&text));
    let row = |needle: &str| text[..text.find(needle).unwrap()].matches('\n').count();
    let folds = t.folds(&text);
    assert!(folds
        .iter()
        .any(|f| f.start_row == row("## Code") && f.end_row == row("## New") - 2));
    assert!(folds.iter().any(|f| f.start_row == row("## New")));
    // Bold typed into a paragraph.
    let at = text.find("Under it.").unwrap();
    edit(&mut t, &mut text, at, at, "**new** ");
    assert_eq!(keys_at(&text, "new", 0), ["markup.bold"]);
}

/// What a key costs in a large Markdown file: WEEP's README forty times
/// (a megabyte, thousands of inline layers) with a 400-line Rust fence,
/// a character typed in the fence and in a paragraph, each followed by
/// the parse the document runs. Ignored: run it with `--release --
/// --ignored --nocapture`.
#[test]
#[ignore]
fn a_key_in_a_large_file_costs() {
    use std::time::Instant;
    let readme = include_str!("../../../README.md");
    let fence = format!(
        "```rust\n{}```\n\n",
        "fn f(x: u8) -> u8 { x + 1 }\n".repeat(400)
    );
    let mut text = format!("{}{fence}{}", readme.repeat(20), readme.repeat(20));
    let started = Instant::now();
    let mut t = tree(&text);
    println!(
        "parse: {:?}, {} layers",
        started.elapsed(),
        t.layers().len()
    );
    for (what, needle) in [
        ("fence", "x + 1 }\n```"),
        ("paragraph", "native code editor"),
    ] {
        let at = text.find(needle).unwrap() + 1;
        let started = Instant::now();
        edit(&mut t, &mut text, at, at, "y");
        println!("a key in the {what}: {:?}", started.elapsed());
        let started = Instant::now();
        edit(&mut t, &mut text, at, at, "\n");
        println!("a line in the {what}: {:?}", started.elapsed());
    }
    assert_eq!(t.folds(&text), tree(&text).folds(&text));
}

#[test]
fn a_table_has_coloured_marks_and_inlines_in_its_cells() {
    let text = "| A | B |\n| --- | :-: |\n| x | on `keys` and *it* |\n";
    assert_eq!(keys_at(text, "|", 0), ["keyword"]);
    assert_eq!(keys_at(text, "---", 0), ["keyword"]);
    assert_eq!(keys_at(text, "|", 6), ["keyword"], "a row's pipe");
    assert_eq!(keys_at(text, "keys", 0), ["weep.markup.code.span"]);
    assert_eq!(keys_at(text, "it", 0), ["markup.italic"]);
    assert!(keys_at(text, "x", 0).is_empty());
}

#[test]
fn a_links_address_is_what_its_parentheses_hold() {
    let text = "on [GPUI](https://gpui.rs), an ![a](b.png \"t\") and [![i](i.svg)](x/y)\n\n[r][ref] (no)\n";
    let found: Vec<&str> = tree(text)
        .link_addresses()
        .into_iter()
        .map(|r| &text[r])
        .collect();
    assert_eq!(found, ["https://gpui.rs", "b.png \"t\"", "i.svg", "x/y"]);
    assert!(tree("fn f(a: u8) {}").link_addresses().is_empty());
}
