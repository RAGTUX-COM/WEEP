//! HTML's obsolete attributes (`align` on a `<p>`, `bgcolor` on a
//! `<table>`), after the JetBrains IDEs' "Obsolete attribute" inspection.
//!
//! The list is the HTML Standard's own ("Non-conforming features": the
//! attributes obsolete on elements still part of the language), bundled as
//! `data/html/obsolete-attributes.txt` by
//! `tools/html/make_obsolete_attributes.py` (CC BY 4.0, WHATWG). What the
//! standard lists with an exception is not in it, so nothing is said that
//! may be right.
//!
//! [`obsolete_attributes`] reads a tree's HTML: an HTML file's own, and
//! the HTML layers of a host (a Markdown file's HTML blocks).

use crate::{Language, SyntaxTree};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::OnceLock;
use tree_sitter::{Node, Tree};

const LIST: &str = include_str!("../data/html/obsolete-attributes.txt");

/// An obsolete attribute in a text: its name's bytes, and what it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Obsolete {
    /// The attribute's name in the text, in bytes.
    pub range: Range<usize>,
    /// The name, lower case.
    pub attribute: String,
    /// The element's name, lower case.
    pub element: String,
}

/// The list: an attribute's elements, `*` for every element.
fn list() -> &'static HashMap<&'static str, HashSet<&'static str>> {
    static LIST_READ: OnceLock<HashMap<&'static str, HashSet<&'static str>>> = OnceLock::new();
    LIST_READ.get_or_init(|| {
        LIST.lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once(": "))
            .map(|(attribute, elements)| (attribute, elements.split(' ').collect()))
            .collect()
    })
}

/// Whether `attribute` is obsolete on `element`, whatever their case.
pub fn is_obsolete(element: &str, attribute: &str) -> bool {
    let (element, attribute) = (element.to_ascii_lowercase(), attribute.to_ascii_lowercase());
    list()
        .get(attribute.as_str())
        .is_some_and(|on| on.contains(element.as_str()) || on.contains("*"))
}

/// The obsolete attributes in `tree`'s HTML, in the text's order. `text`
/// is the text the tree was parsed from.
pub fn obsolete_attributes(tree: &SyntaxTree, text: &str) -> Vec<Obsolete> {
    let mut found = Vec::new();
    if tree.language() == Language::Html {
        in_tree(tree.tree(), text, &mut found);
    }
    for layer in tree.layers() {
        if layer.language() == Language::Html {
            in_tree(layer.tree(), text, &mut found);
        }
    }
    found.sort_by_key(|o| (o.range.start, o.range.end));
    found.dedup();
    found
}

fn in_tree(tree: &Tree, text: &str, found: &mut Vec<Obsolete>) {
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        if matches!(node.kind(), "start_tag" | "self_closing_tag") {
            in_tag(node, text, found);
        }
        // A tag holds no tag: its children are read above.
        if node.kind() != "start_tag"
            && node.kind() != "self_closing_tag"
            && cursor.goto_first_child()
        {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

fn in_tag(tag: Node, text: &str, found: &mut Vec<Obsolete>) {
    let mut cursor = tag.walk();
    let children: Vec<Node> = tag.named_children(&mut cursor).collect();
    let name = |n: &Node| text.get(n.byte_range()).map(str::to_ascii_lowercase);
    let Some(element) = children
        .iter()
        .find(|n| n.kind() == "tag_name")
        .and_then(name)
    else {
        return;
    };
    for attribute in children.iter().filter(|n| n.kind() == "attribute") {
        let mut cursor = attribute.walk();
        let Some(at) = attribute
            .named_children(&mut cursor)
            .find(|n| n.kind() == "attribute_name")
        else {
            continue;
        };
        let Some(attribute) = name(&at) else {
            continue;
        };
        if is_obsolete(&element, &attribute) {
            found.push(Obsolete {
                range: at.byte_range(),
                attribute,
                element: element.clone(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(language: Language, text: &str) -> Vec<(String, String, String)> {
        let tree = SyntaxTree::parse(language, text).unwrap();
        obsolete_attributes(&tree, text)
            .into_iter()
            .map(|o| (text[o.range.clone()].to_string(), o.attribute, o.element))
            .collect()
    }

    fn row(text: &str, attribute: &str, element: &str) -> (String, String, String) {
        (text.into(), attribute.into(), element.into())
    }

    #[test]
    fn the_list_knows_an_attribute_by_its_element() {
        assert!(is_obsolete("p", "align"));
        assert!(is_obsolete("H1", "ALIGN"));
        assert!(is_obsolete("h6", "align"));
        assert!(is_obsolete("table", "bgcolor"));
        // On every element.
        assert!(is_obsolete("span", "contextmenu"));
        // Not obsolete there.
        assert!(!is_obsolete("span", "align"));
        assert!(!is_obsolete("a", "href"));
        assert!(!is_obsolete("img", "width"));
        // Listed with an exception: left alone.
        assert!(!is_obsolete("img", "border"));
        assert!(!is_obsolete("a", "name"));
    }

    #[test]
    fn an_html_files_obsolete_attributes_are_found() {
        let text = "<body bgcolor=\"#fff\">\n<P Align=center class=x>a</P>\n<img src=a.png align=left />\n<br clear=all>\n</body>\n";
        assert_eq!(
            found(Language::Html, text),
            vec![
                row("bgcolor", "bgcolor", "body"),
                row("Align", "align", "p"),
                row("align", "align", "img"),
                row("clear", "clear", "br"),
            ]
        );
        assert!(found(Language::Html, "<p class=\"a\">x <a href=\"#y\">y</a></p>").is_empty());
    }

    #[test]
    fn a_markdown_files_html_blocks_are_read() {
        let text = "<p align=\"center\">\n  <img alt=\"é\" src=\"a.svg\" width=\"8\">\n</p>\n\n<h1 align=\"center\">W</h1>\n\nText with `<p align=\"x\">` in code.\n\n```html\n<p align=\"center\">\n```\n";
        let all = found(Language::Markdown, text);
        // The two blocks, and the fence's HTML (a layer of HTML too).
        assert_eq!(all[0], row("align", "align", "p"));
        assert_eq!(all[1], row("align", "align", "h1"));
        assert!(all.len() <= 3);
        // Nothing of a language that holds no HTML.
        assert!(found(Language::Rust, "fn main() { let align = 1; }").is_empty());
    }
}
