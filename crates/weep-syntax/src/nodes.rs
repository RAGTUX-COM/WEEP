//! A tree's nodes without its parser ([`Nodes`]): what a caller keeps while
//! it edits the text, to ask about the text as it was (Helix mode's
//! tree-sitter keys run inside one edit of the buffer, where the document's
//! own tree is out of reach). Trees are cheap to clone.

use crate::structure::SyntaxTree;
use std::ops::Range;
use tree_sitter::Tree;

/// The file's own tree and its layers', as they were when taken.
#[derive(Clone)]
pub struct Nodes {
    language: crate::Language,
    tree: Tree,
    /// Each embedded range's tree with the bytes it spans.
    layers: Vec<(Tree, Range<usize>)>,
}

impl SyntaxTree {
    /// The nodes as they are now.
    pub fn nodes(&self) -> Nodes {
        Nodes {
            language: self.language(),
            tree: self.tree().clone(),
            layers: self
                .layers()
                .iter()
                .filter_map(|l| {
                    let span = l.ranges.first()?.start..l.ranges.last()?.end;
                    Some((l.tree.clone(), span))
                })
                .collect(),
        }
    }
}

impl Nodes {
    /// The innermost layer that holds `range`, then the file's own tree.
    fn trees(&self, range: &Range<usize>) -> impl Iterator<Item = &Tree> {
        let mut inside: Vec<&(Tree, Range<usize>)> = self
            .layers
            .iter()
            .filter(|(_, span)| span.start <= range.start && range.end <= span.end)
            .collect();
        inside.sort_by_key(|(_, span)| span.len());
        inside
            .into_iter()
            .map(|(tree, _)| tree)
            .chain(std::iter::once(&self.tree))
    }

    /// [`SyntaxTree::expand`] on the kept trees.
    pub fn expand(&self, range: Range<usize>) -> Option<Range<usize>> {
        self.trees(&range)
            .find_map(|tree| SyntaxTree::expand_in(tree, range.clone()))
    }

    /// [`SyntaxTree::shrink`] on the kept trees.
    pub fn shrink(&self, range: Range<usize>, byte: usize) -> Option<Range<usize>> {
        self.trees(&range)
            .find_map(|tree| SyntaxTree::shrink_in(tree, range.clone(), byte))
    }

    /// The named node after (or before) the smallest named node that holds
    /// `range`, in its parent; with none there, the parent's own, and so on
    /// outwards. None at the tree's edge.
    pub fn sibling(&self, range: Range<usize>, next: bool) -> Option<Range<usize>> {
        self.trees(&range)
            .find_map(|tree| sibling_in(tree, range.clone(), next))
    }

    /// The named children of the parent of the smallest node that holds
    /// `range` (a keyword or a mark too): the node's named siblings and,
    /// when it is named, itself. Empty at the root.
    pub fn siblings(&self, range: Range<usize>) -> Vec<Range<usize>> {
        self.trees(&range)
            .map(|tree| {
                let node = tree
                    .root_node()
                    .descendant_for_byte_range(range.start, range.end);
                node.and_then(|n| n.parent())
                    .map(named_children)
                    .unwrap_or_default()
            })
            .find(|found| !found.is_empty())
            .unwrap_or_default()
    }

    /// The named children of the smallest node that holds `range`.
    pub fn children(&self, range: Range<usize>) -> Vec<Range<usize>> {
        self.trees(&range)
            .map(|tree| {
                let node = tree
                    .root_node()
                    .descendant_for_byte_range(range.start, range.end);
                node.map(named_children).unwrap_or_default()
            })
            .find(|found| !found.is_empty())
            .unwrap_or_default()
    }

    /// A data structure's entries, by the nodes' kinds whatever the
    /// grammar: a `pair` (JSON's and TOML's `key: value`) and each element
    /// of an `array`, in text order; and what is inside one: a pair's key
    /// and its value.
    pub fn entries(&self) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        let (mut around, mut inside) = (Vec::new(), Vec::new());
        self.each_node(&mut |node| match node.kind() {
            "pair" => {
                around.push(node.start_byte()..node.end_byte());
                inside.extend(named_children(node));
            }
            "array" => around.extend(named_children(node)),
            _ => {}
        });
        sorted(around, inside)
    }

    /// The elements of a markup text, by the nodes' kinds: HTML's `element`
    /// (the hosts over its nodes too) and JSX's, in text order; and what is
    /// inside one: what lies between its opening and its closing tag.
    pub fn elements(&self) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        let (mut around, mut inside) = (Vec::new(), Vec::new());
        self.each_node(&mut |node| {
            if !matches!(
                node.kind(),
                "element"
                    | "script_element"
                    | "style_element"
                    | "jsx_element"
                    | "jsx_self_closing_element"
            ) {
                return;
            }
            around.push(node.start_byte()..node.end_byte());
            let count = node.named_child_count();
            if count < 2 {
                return;
            }
            let (Some(open), Some(close)) =
                (node.named_child(0), node.named_child(count as u32 - 1))
            else {
                return;
            };
            let opens = matches!(open.kind(), "start_tag" | "jsx_opening_element");
            let closes = matches!(close.kind(), "end_tag" | "jsx_closing_element");
            if opens && closes && open.end_byte() < close.start_byte() {
                inside.push(open.end_byte()..close.start_byte());
            }
        });
        sorted(around, inside)
    }

    /// The tests `text` declares, in text order, and their bodies: the test
    /// calls and functions [`SyntaxTree::test_calls`] reads (not the groups
    /// they are in), and in Rust a function under a `test` attribute
    /// (`#[test]`, `#[tokio::test]`), which no test call is.
    pub fn tests(&self, text: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        let root = self.tree.root_node();
        let mut around: Vec<Range<usize>> = Vec::new();
        if self.language == crate::Language::Rust {
            each(root, &mut |node| {
                if node.kind() == "function_item" && under_test_attribute(node, text) {
                    around.push(node.start_byte()..node.end_byte());
                }
            });
        } else if crate::testcalls::reads(self.language) {
            let calls = SyntaxTree::test_calls_in(self.language, root, text);
            around.extend(calls.into_iter().filter(|c| !c.group).map(|c| c.range));
        }
        let inside = around
            .iter()
            .filter_map(|r| {
                let node = root.descendant_for_byte_range(r.start, r.end)?;
                body_of(node).map(|b| b.start_byte()..b.end_byte())
            })
            .collect();
        sorted(around, inside)
    }

    fn each_node(&self, f: &mut dyn FnMut(tree_sitter::Node)) {
        each(self.tree.root_node(), f);
        for (tree, _) in &self.layers {
            each(tree.root_node(), f);
        }
    }
}

fn sorted(
    mut around: Vec<Range<usize>>,
    mut inside: Vec<Range<usize>>,
) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    for list in [&mut around, &mut inside] {
        list.retain(|r| !r.is_empty());
        list.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
        list.dedup();
    }
    (around, inside)
}

/// Every node under `node`, itself first.
fn each(node: tree_sitter::Node, f: &mut dyn FnMut(tree_sitter::Node)) {
    let mut cursor = node.walk();
    loop {
        f(cursor.node());
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() || cursor.node() == node {
                return;
            }
        }
    }
}

fn named_children(node: tree_sitter::Node) -> Vec<Range<usize>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|c| !c.is_extra())
        .map(|c| c.start_byte()..c.end_byte())
        .collect()
}

/// The first node at or under `node` that has a `body`, breadth first: its
/// body (a test call's callback's block, a test function's).
fn body_of(node: tree_sitter::Node) -> Option<tree_sitter::Node> {
    let mut queue = std::collections::VecDeque::from([node]);
    let mut seen = 0;
    while let Some(n) = queue.pop_front() {
        if let Some(body) = n.child_by_field_name("body") {
            return Some(body);
        }
        seen += 1;
        if seen > 4096 {
            return None;
        }
        let mut cursor = n.walk();
        queue.extend(n.named_children(&mut cursor));
    }
    None
}

/// Whether one of the attributes right above a Rust function names `test`
/// as its path's last part.
fn under_test_attribute(function: tree_sitter::Node, text: &str) -> bool {
    let mut above = function.prev_named_sibling();
    while let Some(node) = above {
        match node.kind() {
            "attribute_item" => {
                let inner = text.get(node.start_byte()..node.end_byte()).unwrap_or("");
                let path = inner
                    .trim_start_matches("#[")
                    .split(['(', ']', ' ', '='])
                    .next()
                    .unwrap_or("");
                if path.rsplit("::").next() == Some("test") {
                    return true;
                }
            }
            "line_comment" | "block_comment" => {}
            _ => return false,
        }
        above = node.prev_named_sibling();
    }
    false
}

fn sibling_in(tree: &Tree, range: Range<usize>, next: bool) -> Option<Range<usize>> {
    let root = tree.root_node();
    let mut node = root.descendant_for_byte_range(range.start, range.end)?;
    while !node.is_named() {
        node = node.parent()?;
    }
    loop {
        let sibling = if next {
            node.next_named_sibling()
        } else {
            node.prev_named_sibling()
        };
        if let Some(s) = sibling {
            return Some(s.start_byte()..s.end_byte());
        }
        node = node.parent()?;
    }
}

#[cfg(test)]
mod tests {
    use crate::{Language, SyntaxTree};

    #[test]
    fn kept_nodes_answer_as_the_tree_and_name_siblings() {
        let text = "fn a(x: u8, yy: u8) {}\nfn b() {}\n";
        let tree = SyntaxTree::parse(Language::Rust, text).unwrap();
        let nodes = tree.nodes();
        let x = text.find("x: u8").unwrap();
        let yy = text.find("yy: u8").unwrap();
        // The parameter `x: u8`, from its name.
        let param = nodes.expand(x..x + 1).unwrap();
        assert_eq!(&text[param.clone()], "x: u8");
        assert_eq!(nodes.expand(x..x + 1), tree.expand(x..x + 1));
        assert_eq!(nodes.sibling(param.clone(), true), Some(yy..yy + 6));
        assert_eq!(nodes.sibling(yy..yy + 6, false), Some(param.clone()));
        // The last parameter has no next one: the parameter list's does.
        let after = nodes.sibling(yy..yy + 6, true).unwrap();
        assert_eq!(&text[after], "{}");
        // A function's next sibling is the next function.
        let first = 0..text.find('\n').unwrap();
        let second = nodes.sibling(first.clone(), true).unwrap();
        assert_eq!(&text[second.clone()], "fn b() {}");
        assert_eq!(nodes.sibling(second.clone(), true), None);
        assert_eq!(nodes.shrink(first.clone(), 0), tree.shrink(first, 0));
    }

    fn texts<'a>(text: &'a str, ranges: &[std::ops::Range<usize>]) -> Vec<&'a str> {
        ranges.iter().map(|r| &text[r.clone()]).collect()
    }

    #[test]
    fn all_siblings_and_all_children_are_the_named_nodes() {
        // As hx 25.07.1 selects them with Alt-a and Alt-I on this text.
        let text = "fn a(x: u8, yy: u8, z: u8) {}\nfn b() {}\n";
        let nodes = SyntaxTree::parse(Language::Rust, text).unwrap().nodes();
        let x = text.find("x: u8").unwrap();
        let params = ["x: u8", "yy: u8", "z: u8"];
        assert_eq!(texts(text, &nodes.siblings(x..x + 5)), params);
        assert_eq!(texts(text, &nodes.siblings(x..x + 1)), ["x", "u8"]);
        // From a keyword: the named nodes beside it.
        assert_eq!(
            texts(text, &nodes.siblings(0..1)),
            ["a", "(x: u8, yy: u8, z: u8)", "{}"]
        );
        let list = text.find('(').unwrap()..text.find(')').unwrap() + 1;
        assert_eq!(texts(text, &nodes.children(list)), params);
        assert_eq!(texts(text, &nodes.children(x..x + 5)), ["x", "u8"]);
        assert!(nodes.children(x..x + 1).is_empty());
        let line = 0..text.find('\n').unwrap() + 1;
        assert_eq!(nodes.children(line).len(), 2);
    }

    #[test]
    fn entries_are_pairs_and_list_elements() {
        // As hx 25.07.1's `e` object on this JSON.
        let text = r#"{"a": 1, "b": [1, 2], "c": {"d": 3}}"#;
        let nodes = SyntaxTree::parse(Language::Json, text).unwrap().nodes();
        let (around, inside) = nodes.entries();
        assert_eq!(
            texts(text, &around),
            [
                r#""a": 1"#,
                r#""b": [1, 2]"#,
                "1",
                "2",
                r#""c": {"d": 3}"#,
                r#""d": 3"#
            ]
        );
        assert_eq!(
            texts(text, &inside),
            [
                r#""a""#,
                "1",
                r#""b""#,
                "[1, 2]",
                r#""c""#,
                r#"{"d": 3}"#,
                r#""d""#,
                "3"
            ]
        );
        let text = "a = 1\n[t]\nb = [1, 2]\nc = \"x\"\n";
        let nodes = SyntaxTree::parse(Language::Toml, text).unwrap().nodes();
        let (around, inside) = nodes.entries();
        assert_eq!(
            texts(text, &around),
            ["a = 1", "b = [1, 2]", "1", "2", "c = \"x\""]
        );
        assert_eq!(texts(text, &inside)[..2], ["a", "1"]);
    }

    #[test]
    fn elements_are_the_markups_and_their_content() {
        let text = "<div><p>one <b>two</b></p><br/><p>three</p></div>\n";
        let nodes = SyntaxTree::parse(Language::Html, text).unwrap().nodes();
        let (around, inside) = nodes.elements();
        assert_eq!(
            texts(text, &around),
            [
                "<div><p>one <b>two</b></p><br/><p>three</p></div>",
                "<p>one <b>two</b></p>",
                "<b>two</b>",
                "<br/>",
                "<p>three</p>"
            ]
        );
        assert_eq!(
            texts(text, &inside),
            [
                "<p>one <b>two</b></p><br/><p>three</p>",
                "one <b>two</b>",
                "two",
                "three"
            ]
        );
        let text = "const a = <div><p>one</p><br/></div>;\n";
        let nodes = SyntaxTree::parse(Language::Tsx, text).unwrap().nodes();
        let (around, inside) = nodes.elements();
        assert_eq!(
            texts(text, &around),
            ["<div><p>one</p><br/></div>", "<p>one</p>", "<br/>"]
        );
        assert_eq!(texts(text, &inside), ["<p>one</p><br/>", "one"]);
    }

    #[test]
    fn tests_are_the_test_calls_and_rusts_test_functions() {
        let text = "fn a() {}\n#[test]\nfn t1() { let x = 1; }\nfn b() {}\n#[tokio::test]\n// why\n#[ignore]\nasync fn t2() {}\n#[derive(Debug)]\nstruct S;\n";
        let nodes = SyntaxTree::parse(Language::Rust, text).unwrap().nodes();
        let (around, inside) = nodes.tests(text);
        assert_eq!(
            texts(text, &around),
            ["fn t1() { let x = 1; }", "async fn t2() {}"]
        );
        assert_eq!(texts(text, &inside), ["{ let x = 1; }", "{}"]);
        let text = "describe(\"g\", () => {\n  test(\"a\", () => { x(); });\n});\nfoo();\n";
        let nodes = SyntaxTree::parse(Language::JavaScript, text)
            .unwrap()
            .nodes();
        let (around, inside) = nodes.tests(text);
        assert_eq!(texts(text, &around), ["test(\"a\", () => { x(); })"]);
        assert_eq!(texts(text, &inside), ["{ x(); }"]);
        // As hx 25.07.1's `T` object on this Python: the test functions.
        let text = "def test_a():\n    pass\n\ndef b():\n    pass\n\ndef test_c():\n    pass\n";
        let nodes = SyntaxTree::parse(Language::Python, text).unwrap().nodes();
        let (around, inside) = nodes.tests(text);
        assert_eq!(
            texts(text, &around),
            ["def test_a():\n    pass", "def test_c():\n    pass"]
        );
        assert_eq!(texts(text, &inside), ["pass", "pass"]);
        // A grammar with no tests to read.
        let nodes = SyntaxTree::parse(Language::Json, "[1]").unwrap().nodes();
        assert_eq!(nodes.tests("[1]"), (Vec::new(), Vec::new()));
    }
}
