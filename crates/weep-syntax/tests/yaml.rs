//! YAML (`docs/yaml.md`): the colours measured in Fleet, the symbols, the
//! folds and Enter.

use weep_syntax::indent::next_indent;
use weep_syntax::{enclosing_heads, Highlighter, Language, SymbolKind, SyntaxTree};

/// The key a file's text at `needle` is painted in, `"text"` for none.
fn key_at(source: &str, needle: &str) -> &'static str {
    let at = source.find(needle).unwrap_or_else(|| panic!("{needle}"));
    Highlighter::new()
        .highlight(Language::Yaml, source.as_bytes())
        .iter()
        .find(|s| s.range.contains(&at))
        .map_or("text", |s| s.attribute)
}

const COLOURS: &str = r#"%YAML 1.2
---
# a comment
plain: words here
"double key": 1
'single key': 2.5
flow: {inside: yes, list: [one, 'two', "three\n"]}
yes: true
none: null
date: 2026-12-27
expr: ${{ github.ref }}
base: &anchored
  size: 3
copy: *anchored
merged:
  <<: *anchored
tagged: !!str 12
own: !Ref Thing
literal: |
  echo literal
folded: >-
  some folded
? complex
: answer
...
"#;

/// Each token as it was read off Fleet 1.48's screen on 27 December 2026
/// (`docs/fleet-probe.md`, "YAML: the colours of a file").
#[test]
fn the_colours_are_fleets() {
    for (needle, key) in [
        ("%YAML", "value.yaml"),
        ("# a comment", "comment"),
        ("plain:", "key.yaml"),
        ("words here", "value.yaml"),
        ("\"double key", "key.yaml"),
        ("1\n", "value.yaml"),
        ("'single key", "key.yaml"),
        ("inside", "key.yaml"),
        ("one,", "value.yaml"),
        ("'two'", "value.yaml"),
        ("\"three", "string"),
        ("\\n", "string.escape"),
        ("true", "value.yaml"),
        ("null", "value.yaml"),
        ("2026-12-27", "value.yaml"),
        ("${{ github", "value.yaml"),
        ("anchored\n  size", "identifier.anchor.yaml"),
        ("anchored\nmerged", "identifier.alias.yaml"),
        ("<<", "punctuation.operator.merge.yaml"),
        ("!!str", "schema.yaml"),
        ("!Ref", "schema.yaml"),
        ("Thing", "value.yaml"),
        ("|\n", "text"),
        ("echo literal", "text"),
        (">-", "value.yaml"),
        ("some folded", "value.yaml"),
        ("complex", "value.yaml"),
        ("answer", "value.yaml"),
    ] {
        assert_eq!(key_at(COLOURS, needle), key, "{needle:?}");
    }
    for mark in [
        "---",
        "&anchored",
        "*anchored",
        "{inside",
        "...",
        "? complex",
    ] {
        assert!(
            ["punctuation", "text"].contains(&key_at(COLOURS, mark)),
            "{mark}: {}",
            key_at(COLOURS, mark)
        );
    }
}

fn tree(text: &str) -> SyntaxTree {
    SyntaxTree::parse(Language::Yaml, text).unwrap()
}

/// The rows seen in Fleet's Symbols on this very file.
#[test]
fn the_symbols_are_the_keys() {
    let text = "a:\n  b:\n    c: 1\n    d: 2\n  e: [1,\n    2]\nlist:\n  - x: 1\n    y: 2\n  - z\ntext: |\n  one\n---\nsecond:\n  \"k\": v\n";
    let symbols = tree(text).symbols(text);
    let rows: Vec<(usize, SymbolKind, &str)> = symbols
        .iter()
        .map(|s| (s.depth, s.kind, s.name.as_str()))
        .collect();
    use SymbolKind::{Array, Key, Object};
    assert_eq!(
        rows,
        [
            (0, Object, "a"),
            (1, Object, "b"),
            (2, Key, "c"),
            (2, Key, "d"),
            (1, Array, "e"),
            (2, Key, "1"),
            (2, Key, "2"),
            (0, Array, "list"),
            (1, Key, "x"),
            (1, Key, "y"),
            (1, Key, "z"),
            (0, Key, "text"),
            (0, Object, "second"),
            (1, Key, "k"),
        ]
    );
    // Goto finds the keys three deep outside lists.
    let deep = "a:\n  b:\n    c:\n      d: 1\nl:\n  - x: 1\n";
    let found: Vec<String> = weep_syntax::symbols::searched(&tree(deep).symbols(deep))
        .into_iter()
        .map(|s| s.name)
        .collect();
    assert_eq!(found, ["a", "b", "c", "l"]);
}

#[test]
fn pairs_items_and_documents_fold() {
    let text = "a:\n  b:\n    c: 1\n  e: [1,\n    2]\nlist:\n  - x: 1\n    y:\n      z: 1\n  - one\ntext: |\n  one\n  two\n---\nk: v\nl: w\n";
    let folds = tree(text).folds(text);
    let rows: Vec<_> = folds.iter().map(|f| (f.start_row, f.end_row)).collect();
    // `e`'s row folds once, at its bracket, and the item's once, whole.
    assert_eq!(
        rows,
        [
            (0, 4),
            (1, 2),
            (3, 4),
            (5, 9),
            (6, 8),
            (7, 8),
            (10, 12),
            (13, 15)
        ]
    );
    assert_eq!(enclosing_heads(&folds, 8), [5, 6, 7]);
}

/// Each line's end, and where Enter puts the caret (a unit of two).
#[test]
fn enter_goes_in_after_a_key_and_on_in_a_list() {
    for (line, next) in [
        ("steps:", "  "),
        ("  with: # why", "    "),
        ("base: &a", "  "),
        ("run: |", "  "),
        ("run: >-", "  "),
        ("a: 1", ""),
        ("  a: b:c", "  "),
        ("# note:", ""),
        ("---", ""),
        ("- uses: a", "  "),
        ("  - uses: a", "    "),
        ("- name:", "    "),
        ("- run: |", "    "),
        ("- plain", "- "),
        ("  - plain # why", "  - "),
        ("- - a", "  - "),
        ("-", ""),
        ("- 'open", "  "),
        ("- [a,", "  "),
        ("- http://x", "- "),
        ("\"a: b\"", ""),
        ("it's: ", "  "),
    ] {
        let indent = &line[..line.len() - line.trim_start().len()];
        assert_eq!(
            next_indent(Language::Yaml, line, indent, "  "),
            next,
            "{line:?}"
        );
    }
}

#[test]
fn comments_brackets_and_selection() {
    assert_eq!(Language::Yaml.line_comment(), Some("# "));
    let text = "a: [1, 2] # [\nb: a#c\n";
    let tree = tree(text);
    assert_eq!(tree.matching_bracket(3), Some((3, 8)));
    assert_eq!(tree.comments(text).len(), 1);
    // The value, then the pair.
    let one = tree.expand(17..18).unwrap();
    assert_eq!(&text[one], "a#c");
}

/// Errors are problems (`corpus`), but not a Helm template's.
#[test]
fn errors_are_said_but_not_a_templates() {
    assert!(!tree("a: 'open\nb: 1\n").problems().is_empty());
    let helm = "a: 1\n{{- if .Values.b }}\nb: {{ .Values.b }}\n{{- end }}\n";
    assert!(tree(helm).tree().root_node().has_error());
    assert!(tree(helm).problems().is_empty() && tree(helm).errors().is_empty());
    assert!(tree("on: ${{ github.ref }}\n").problems().is_empty());
}

/// A Markdown file's fence and front matter are painted as YAML, and add
/// nothing to its symbols.
#[test]
fn markdown_holds_yaml() {
    let text = "---\ntitle: Words\n---\n\n# Head\n\n```yaml\nkey: value\n```\n";
    let tree = SyntaxTree::parse(Language::Markdown, text).unwrap();
    let spans = Highlighter::new().highlight_tree(&tree, text, 0..text.len());
    let at = |needle: &str| {
        let at = text.find(needle).unwrap();
        spans
            .iter()
            .find(|s| s.range.contains(&at))
            .unwrap()
            .attribute
    };
    assert_eq!((at("title"), at("Words")), ("key.yaml", "value.yaml"));
    assert_eq!((at("key"), at("value")), ("key.yaml", "value.yaml"));
    let names: Vec<_> = tree.symbols(text).into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["Head"]);
}

/// What each reading of a file of 22,500 lines takes (`--release`).
#[test]
#[ignore = "prints times"]
fn the_time_a_large_file_takes() {
    let mut text = String::from("items:\n");
    for i in 0..2500 {
        text += &format!("  - name: item-{i}\n    id: {i}\n    enabled: true\n    tags: [a, \"b{i}\", c]\n    meta: &m{i}\n      owner: team\n      note: |\n        line one of {i}\n        line two\n");
    }
    fn timed<T>(what: &str, f: impl FnOnce() -> T) -> T {
        let start = std::time::Instant::now();
        let out = f();
        println!("{what}: {:?}", start.elapsed());
        out
    }
    let mut tree = timed("parse", || tree(&text));
    timed("folds", || tree.folds(&text));
    let symbols = timed("symbols", || tree.symbols(&text));
    timed("the Symbols tool's rows", || {
        weep_syntax::outline::Outline::new(&symbols)
    });
    timed("problems", || tree.problems());
    timed("comments", || tree.comments(&text));
    let h = Highlighter::new();
    timed("60 lines' colours", || {
        h.highlight_tree(&tree, text.as_str(), text.len() - 1500..text.len())
    });
    timed("all colours", || {
        h.highlight_tree(&tree, text.as_str(), 0..text.len())
    });
    let end = text.len();
    let row = text.lines().count();
    text.push('x');
    timed("a letter typed at the end", || {
        tree.reparse_edited(
            &weep_syntax::InputEdit {
                start_byte: end,
                old_end_byte: end,
                new_end_byte: end + 1,
                start_position: weep_syntax::Point::new(row, 0),
                old_end_position: weep_syntax::Point::new(row, 0),
                new_end_position: weep_syntax::Point::new(row, 1),
            },
            &text,
        )
    });
    timed("problems of the broken file", || tree.problems());
}

/// Every YAML file under the folders of `WEEP_YAML_CORPUS` (split at `:`):
/// how many the grammar misreads. The figures are in `docs/yaml.md`.
#[test]
#[ignore = "reads a corpus named by WEEP_YAML_CORPUS"]
fn corpus() {
    fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                files(&path, out);
            } else if path.extension().is_some_and(|e| e == "yml" || e == "yaml") {
                out.push(path);
            }
        }
    }
    for dir in std::env::var("WEEP_YAML_CORPUS").unwrap().split(':') {
        let mut all = Vec::new();
        files(dir.as_ref(), &mut all);
        let mut wrong = Vec::new();
        let (mut templates, mut said) = (0, Vec::new());
        for f in &all {
            let Ok(text) = std::fs::read_to_string(f) else {
                continue;
            };
            let tree = SyntaxTree::parse(Language::Yaml, &text).unwrap();
            if tree.tree().root_node().has_error() {
                if text.contains("{{") || text.contains("{%") {
                    if !tree.problems().is_empty() {
                        said.push(f.display().to_string());
                    }
                    templates += 1;
                } else {
                    wrong.push(f.display().to_string());
                }
            }
        }
        println!(
            "{dir}: {} files, {} with errors, {templates} more templates ({} not told)",
            all.len(),
            wrong.len(),
            said.len()
        );
        for w in wrong.iter().chain(&said).take(8) {
            println!("  {w}");
        }
    }
}
