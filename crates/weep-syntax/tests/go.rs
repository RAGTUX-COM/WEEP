//! The Go pack's rung 0 (`docs/go.md`, "Rung 0: text"): the grammars' colours
//! on Fleet's keys, as Fleet 1.48 paints a `.go` file, a `go.mod` and a
//! `go.work` with Smart Mode off; Go's symbols, folds, brackets, comments
//! and syntax errors; the inheritance its interfaces make; and
//! `complete-statement`'s form for it.

use weep_syntax::relations::{super_via, Role, SuperVia};
use weep_syntax::symbols::outline;
use weep_syntax::{
    complete_statement, enclosing_heads, Highlighter, Language, SymbolKind, SyntaxTree,
};

/// The file Fleet 1.48 was shown (`docs/fleet-probe.md`, "Go: the colours
/// of a file").
const SHAPES: &str = r#"//go:build linux && amd64

// Package shapes draws shapes.
package shapes

import (
	"errors"
	"fmt"
	str "strings"
)

// Limit is the most shapes a canvas holds.
const Limit = 10

const (
	Red Color = iota
	Green
)

var ErrFull = errors.New("canvas is full")

// Color is a shape's colour.
type Color int

// Shape is anything with an area.
type Shape interface {
	Area() float64
	fmt.Stringer
}

type Square struct {
	Side  float64 `json:"side" xml:"s,attr"`
	Label string  // TODO: more
	*Canvas
}

type Pair[K comparable, V any] struct{ Key K; Val V }

func (s *Square) Area() float64 { return s.Side * s.Side }

func (s Square) String() string {
	return fmt.Sprintf("square %v\n", s.Side)
}

func Max[T int | float64](a, b T) T {
	if a > b {
		return a
	}
	return b
}

type Canvas struct {
	shapes []Shape
	ch     chan<- int
	byName map[string]Shape
}

func (c *Canvas) Add(s Shape) error {
	if len(c.shapes) >= Limit {
		return ErrFull
	}
	c.shapes = append(c.shapes, s)
	return nil
}

func main() {
	c := &Canvas{byName: make(map[string]Shape)}
	defer fmt.Println("done")
	for i, s := range c.shapes {
		switch v := s.(type) {
		case *Square:
			fmt.Println(i, v.Side, 'x', 0x1F, 2.5, true, nil)
		default:
			goto end
		}
	}
	go func() { select {} }()
	x := str.ToUpper(`raw
string`)
	_ = x
end:
	panic("unreachable")
}
"#;

const GO_MOD: &str = "module example.com/shapes\n\ngo 1.22\n\ntoolchain go1.22.4\n\nrequire (\n\tgolang.org/x/text v0.14.0 // indirect\n\tgithub.com/google/go-cmp v0.6.0\n)\n\nreplace example.com/old => ../old\n\nexclude golang.org/x/net v1.2.3\n\nretract [v1.0.0, v1.0.5] // broken\n";

const GO_WORK: &str = "go 1.22\n\nuse (\n\t.\n\t./tools\n)\n\nreplace example.com/old => ../old\n";

const GO_SUM: &str = "github.com/google/go-cmp v0.6.0 h1:ofyhxvXcZhMsU5ulbFiLKl/XBFqE1GSq7atu8tAmTRI=\ngithub.com/google/go-cmp v0.6.0/go.mod h1:17dUlkBOakJ0+DkrSSNjCkIjxS6bF9zb3elmeNGIjoY=\n";

/// `source`'s spans in `language` as their bytes and keys, the tree's
/// checked against the whole text's.
fn placed(language: Language, source: &str) -> Vec<(usize, usize, &'static str)> {
    let tree = SyntaxTree::parse(language, source).unwrap();
    let mut highlighter = Highlighter::new();
    let whole = highlighter.highlight(language, source.as_bytes());
    assert!(!whole.is_empty(), "{language:?} paints nothing");
    assert_eq!(
        whole,
        highlighter.highlight_tree(&tree, source, 0..source.len())
    );
    whole
        .into_iter()
        .map(|span| (span.range.start, span.range.end, span.attribute))
        .collect()
}

/// The byte where the `nth` (from 0) `needle` stands after the first
/// `after` in `source`.
fn find(source: &str, after: &str, needle: &str, nth: usize) -> usize {
    let from = source.find(after).unwrap_or_else(|| panic!("no {after:?}"));
    let mut at = from;
    for _ in 0..=nth {
        at = source[at..]
            .find(needle)
            .map(|i| at + i)
            .unwrap_or_else(|| panic!("no {needle:?} after {after:?}"));
        at += 1;
    }
    at - 1
}

/// The key painted at byte `at`; None when nothing paints it, or only keys
/// whose colour is the text's in Fleet's themes.
fn key_at(spans: &[(usize, usize, &'static str)], at: usize) -> Option<&'static str> {
    let found: Vec<&'static str> = spans
        .iter()
        .filter(|(start, end, _)| *start <= at && at < *end)
        .map(|(_, _, key)| *key)
        .collect();
    assert!(found.len() <= 1, "{at}: {found:?}");
    found.first().copied().filter(|key| {
        !matches!(
            *key,
            "identifier" | "identifier.variable" | "punctuation" | "punctuation.operator"
        )
    })
}

fn check(language: Language, source: &str, rows: &[(&str, &str, usize, Option<&str>)]) {
    let spans = placed(language, source);
    for &(after, token, nth, key) in rows {
        let at = find(source, after, token, nth);
        // Every byte of the token, not its first alone.
        for byte in at..at + token.len() {
            assert_eq!(
                key_at(&spans, byte),
                key,
                "{token:?} after {after:?} (byte {})",
                byte - at
            );
        }
    }
}

/// Every token of the probe's file with the key Fleet's colour is (the
/// probe's table; `None` the text's colour).
#[test]
fn shapes_is_painted_as_fleet_paints_it() {
    let kw = Some("keyword");
    check(
        Language::Go,
        SHAPES,
        &[
            // Comments; the build constraint's `go:build` in Fleet's own Go
            // key (the text's colour in its themes), the `//` and the
            // condition the comment's.
            ("//go:build", "//", 0, Some("comment")),
            (
                "//go:build",
                "go:build",
                0,
                Some("comment.buildConstraint.go"),
            ),
            ("//go:build", " linux && amd64", 0, Some("comment")),
            (
                "// Package",
                "// Package shapes draws shapes.",
                0,
                Some("comment"),
            ),
            ("// TODO", "// TODO: more", 0, Some("comment")),
            // The language's words.
            ("package", "package", 0, kw),
            ("package", "shapes", 0, None),
            ("import (", "import", 0, kw),
            ("str \"", "str", 0, None),
            ("const Limit", "const", 0, kw),
            ("var ErrFull", "var", 0, kw),
            ("type Color", "type", 0, kw),
            ("type Shape", "interface", 0, kw),
            ("type Square", "struct", 0, kw),
            ("func (s *Square)", "func", 0, kw),
            ("func (s *Square)", "return", 0, kw),
            ("if a > b", "if", 0, kw),
            ("chan<- int", "chan", 0, kw),
            ("map[string]", "map", 0, kw),
            ("defer", "defer", 0, kw),
            ("for i, s", "for", 0, kw),
            ("for i, s", "range", 0, kw),
            ("switch v", "switch", 0, kw),
            ("switch v", "type", 0, kw),
            ("case *Square", "case", 0, kw),
            ("default:", "default", 0, kw),
            ("goto end", "goto", 0, kw),
            ("go func()", "go", 0, kw),
            ("go func()", "func", 0, kw),
            ("go func()", "select", 0, kw),
            // The predeclared names Fleet knows, a builtin where called.
            ("Red Color", "iota", 0, kw),
            ("0x1F, 2.5", "true", 0, kw),
            ("0x1F, 2.5", "nil", 0, kw),
            ("return nil", "nil", 0, kw),
            ("if len", "len", 0, kw),
            ("= append", "append", 0, kw),
            ("make(map", "make", 0, kw),
            ("panic(", "panic", 0, kw),
            // A type where used is a keyword's colour; where declared, the
            // text's.
            ("type Color int", "Color", 0, None),
            ("type Color int", "int", 0, kw),
            ("Red Color", "Color", 0, kw),
            ("type Shape", "Shape", 0, None),
            ("Area() float64", "float64", 0, kw),
            ("fmt.Stringer", "fmt.Stringer", 0, kw),
            ("type Square", "Square", 0, None),
            ("Side  float64", "float64", 0, kw),
            ("Label string", "string", 0, kw),
            ("*Canvas\n", "Canvas", 0, kw),
            ("type Pair", "Pair", 0, None),
            ("type Pair", "K", 0, None),
            ("type Pair", "comparable", 0, kw),
            ("type Pair", "any", 0, kw),
            ("Key K", "K", 1, kw),
            ("Val V", "V", 1, kw),
            ("func (s *Square)", "Square", 0, kw),
            ("func (s Square)", "Square", 0, kw),
            ("func Max[T", "T", 0, None),
            ("func Max[T", "int", 0, kw),
            ("(a, b T)", "T", 0, kw),
            ("shapes []Shape", "Shape", 0, kw),
            ("Add(s Shape) error", "Shape", 0, kw),
            ("Add(s Shape) error", "error", 0, kw),
            ("c := &Canvas", "Canvas", 0, kw),
            ("case *Square", "Square", 0, kw),
            // A constant where declared; where used, the text's.
            ("const Limit", "Limit", 0, Some("identifier.constant")),
            ("Red Color", "Red", 0, Some("identifier.constant")),
            ("\tGreen", "Green", 0, Some("identifier.constant")),
            (">= Limit", "Limit", 0, None),
            // Every other name: packages, declarations, calls, fields,
            // parameters, receivers, labels.
            ("var ErrFull", "ErrFull", 0, None),
            ("errors.New", "errors", 0, None),
            ("errors.New", "New", 0, None),
            ("\tArea()", "Area", 0, None),
            ("Side  float64", "Side", 0, None),
            ("func (s *Square)", "s", 0, None),
            ("func (s *Square) Area", "Area", 0, None),
            ("func Max", "Max", 0, None),
            ("fmt.Sprintf", "Sprintf", 0, None),
            ("s.Side)", "Side", 0, None),
            ("func main", "main", 0, None),
            ("goto end", "end", 0, None),
            ("end:", "end", 0, None),
            ("str.ToUpper", "ToUpper", 0, None),
            // Strings, runes, raw strings, numbers.
            ("\"errors\"", "\"errors\"", 0, Some("string")),
            ("\"square %v\\n\"", "\"square %v\\n\"", 0, Some("string")),
            ("'x'", "'x'", 0, Some("string")),
            ("`raw", "`raw\nstring`", 0, Some("string")),
            ("Limit = 10", "10", 0, Some("number")),
            ("0x1F", "0x1F", 0, Some("number")),
            ("2.5", "2.5", 0, Some("number")),
            // A field's tag, Fleet's Go keys for it: the first value pink
            // as Fleet showed it, the rest the tag's (the text's colour).
            ("`json", "`json:", 0, Some("metadata.structTag.key.go")),
            ("`json", "\"side\"", 0, Some("metadata.structTag.value.go")),
            (
                "`json",
                " xml:\"s,attr\"`",
                0,
                Some("metadata.structTag.key.go"),
            ),
        ],
    );
}

/// What is laid inside a node: only a comment that starts its line with
/// `//go:build` and a blank, only a raw string's tag of `reflect`'s form.
#[test]
fn only_a_build_constraint_and_a_tags_first_value_are_laid_apart() {
    let source = "//go:build ignore\n//go:buildx no\n\npackage p\n\n\t//go:build indented\n// go:build spaced\ntype T struct {\n\tA int `json:\"a\\\"b\" yaml:\"c\"`\n\tB int \"json:\\\"b\\\"\"\n\tC int `plain text`\n\tD int `  db:\"d\"`\n\tE int `k:\"open`\n}\n\nvar s = `json:\"not a tag\"`\n";
    let spans = placed(Language::Go, source);
    let laid: Vec<(&str, &str)> = spans
        .iter()
        .filter(|(_, _, key)| key.ends_with("buildConstraint.go") || key.ends_with("value.go"))
        .map(|(start, end, key)| (&source[*start..*end], *key))
        .collect();
    assert_eq!(
        laid,
        [
            ("go:build", "comment.buildConstraint.go"),
            ("\"a\\\"b\"", "metadata.structTag.value.go"),
            ("\"d\"", "metadata.structTag.value.go"),
        ]
    );
}

#[test]
fn the_module_files_are_painted_as_fleet_paints_them() {
    let kw = Some("keyword");
    check(
        Language::GoMod,
        GO_MOD,
        &[
            ("module", "module", 0, kw),
            ("module", "example.com/shapes", 0, Some("identifier.type")),
            ("go 1.22", "go", 0, kw),
            ("go 1.22", "1.22", 0, Some("number")),
            ("require", "require", 0, kw),
            ("golang.org/x/text", "golang.org/x/text", 0, Some("string")),
            ("v0.14.0", "v0.14.0", 0, Some("number")),
            ("// indirect", "// indirect", 0, Some("comment")),
            ("replace", "replace", 0, kw),
            ("replace", "example.com/old", 0, Some("string")),
            ("../old", "../old", 0, Some("string")),
            ("exclude", "exclude", 0, kw),
            ("retract", "retract", 0, kw),
            ("[v1.0.0", "v1.0.0", 0, Some("number")),
            // Fleet leaves the line the text's colour; WEEP's estimate.
            ("toolchain", "toolchain", 0, kw),
            ("toolchain", "go1.22.4", 0, Some("number")),
        ],
    );
    check(
        Language::GoWork,
        GO_WORK,
        &[
            ("go 1.22", "go", 0, kw),
            ("go 1.22", "1.22", 0, Some("number")),
            ("./tools", "./tools", 0, Some("string")),
            ("replace", "replace", 0, kw),
            ("replace", "example.com/old", 0, Some("string")),
            // An estimate: Fleet leaves `use` the text's colour.
            ("use", "use", 0, kw),
        ],
    );
    // Fleet shows `go.sum` as plain text: WEEP's estimates.
    check(
        Language::GoSum,
        GO_SUM,
        &[
            ("github.com", "github.com/google/go-cmp", 0, Some("string")),
            ("v0.6.0", "v0.6.0", 0, Some("number")),
            ("h1:", "h1", 0, kw),
        ],
    );
}

#[test]
fn go_files_and_module_files_parse_and_only_go_reports_errors() {
    let tree = SyntaxTree::parse(Language::Go, SHAPES).unwrap();
    assert!(tree.problems().is_empty(), "{:?}", tree.problems());
    for (language, text) in [
        (Language::GoMod, GO_MOD),
        (Language::GoWork, GO_WORK),
        (Language::GoSum, GO_SUM),
    ] {
        let tree = SyntaxTree::parse(language, text).unwrap();
        assert!(!tree.tree().root_node().has_error(), "{language:?}");
        assert!(!language.reports_syntax_errors(), "{language:?}");
    }
    assert!(Language::Go.reports_syntax_errors());
    let broken = "package p\n\nfunc f( {\n";
    let tree = SyntaxTree::parse(Language::Go, broken).unwrap();
    assert!(!tree.problems().is_empty());
    // A newer `go.mod` directive the grammar lacks is no problem.
    let godebug = "module m\n\ngodebug default=go1.21\n";
    let tree = SyntaxTree::parse(Language::GoMod, godebug).unwrap();
    assert!(tree.problems().is_empty());
    // The rows the grammars are named after.
    for (path, language, name) in [
        ("a/main.go", Language::Go, "Go"),
        ("go.mod", Language::GoMod, "Go Modules"),
        ("go.work", Language::GoWork, "Go Modules"),
        ("go.sum", Language::GoSum, "Go Checksums"),
    ] {
        let found = Language::from_path(std::path::Path::new(path));
        assert_eq!(found, Some(language), "{path}");
        assert_eq!(language.display_name(), name);
    }
    assert_eq!(Language::Go.line_comment(), Some("// "));
    assert_eq!(Language::GoSum.line_comment(), None);
}

#[test]
fn types_functions_methods_and_names_are_symbols() {
    let tree = SyntaxTree::parse(Language::Go, SHAPES).unwrap();
    let symbols = tree.symbols(SHAPES);
    let rows: Vec<(String, SymbolKind, usize, Option<String>)> = symbols
        .iter()
        .map(|s| {
            assert_eq!(&SHAPES[s.range.clone()], s.name);
            (s.signature.clone(), s.kind, s.depth, s.container.clone())
        })
        .collect();
    let r = |sig: &str, kind, depth, container: Option<&str>| {
        (sig.to_string(), kind, depth, container.map(str::to_string))
    };
    assert_eq!(
        rows,
        [
            r("Limit", SymbolKind::Constant, 0, None),
            r("Red Color", SymbolKind::Constant, 0, None),
            r("Green", SymbolKind::Constant, 0, None),
            r("ErrFull", SymbolKind::Variable, 0, None),
            r("Color", SymbolKind::Type, 0, None),
            r("Shape", SymbolKind::Trait, 0, None),
            r("Area() float64", SymbolKind::Method, 1, None),
            r("Square", SymbolKind::Struct, 0, None),
            r("Side float64", SymbolKind::Field, 1, Some("Square")),
            r("Label string", SymbolKind::Field, 1, Some("Square")),
            r("Canvas", SymbolKind::Field, 1, Some("Square")),
            r("Pair[K comparable, V any]", SymbolKind::Struct, 0, None),
            r("Key K", SymbolKind::Field, 1, Some("Pair")),
            r("Val V", SymbolKind::Field, 1, Some("Pair")),
            r("Area() float64", SymbolKind::Method, 0, Some("Square")),
            r("String() string", SymbolKind::Method, 0, Some("Square")),
            r(
                "Max[T int | float64](a, b T) T",
                SymbolKind::Function,
                0,
                None
            ),
            r("Canvas", SymbolKind::Struct, 0, None),
            r("shapes []Shape", SymbolKind::Field, 1, Some("Canvas")),
            r("ch chan<- int", SymbolKind::Field, 1, Some("Canvas")),
            r(
                "byName map[string]Shape",
                SymbolKind::Field,
                1,
                Some("Canvas")
            ),
            r("Add(s Shape) error", SymbolKind::Method, 0, Some("Canvas")),
            r("main()", SymbolKind::Function, 0, None),
        ]
    );
    // The Symbols tool lays each method under its receiver's struct, after
    // the struct's fields.
    let tool: Vec<(String, usize)> = outline(&symbols)
        .into_iter()
        .map(|s| (s.signature, s.depth))
        .collect();
    let at = |sig: &str, nth: usize| {
        tool.iter()
            .enumerate()
            .filter(|(_, (s, _))| s == sig)
            .nth(nth)
            .map(|(i, (_, d))| (i, *d))
            .unwrap_or_else(|| panic!("{sig}"))
    };
    let square = at("Square", 0).0;
    assert_eq!(at("Canvas", 0), (square + 3, 1));
    assert_eq!(at("Area() float64", 1), (square + 4, 1));
    assert_eq!(at("String() string", 0), (square + 5, 1));
    let canvas = at("Canvas", 1).0;
    assert_eq!(at("Add(s Shape) error", 0), (canvas + 4, 1));
    assert_eq!(at("main()", 0).1, 0);
}

#[test]
fn blocks_groups_comments_and_brackets_fold() {
    let source = "package p\n\nimport (\n\t\"a\"\n\t\"b\"\n)\n\n/* one\ntwo */\nfunc f(\n\tx int,\n) {\n\tif x > 0 {\n\t\treturn\n\t}\n}\n";
    let tree = SyntaxTree::parse(Language::Go, source).unwrap();
    let folds = tree.folds(source);
    let rows: Vec<(usize, usize)> = folds.iter().map(|f| (f.start_row, f.end_row)).collect();
    assert_eq!(rows, [(2, 5), (7, 8), (9, 11), (11, 15), (12, 14)]);
    assert_eq!(enclosing_heads(&folds, 13), [11, 12]);
    let open = source.find("{\n\t\treturn").unwrap();
    let close = source.find("}\n}").unwrap();
    assert_eq!(tree.matching_bracket(open), Some((open, close)));
    // A `go.mod`'s blocks fold between their parentheses.
    let tree = SyntaxTree::parse(Language::GoMod, GO_MOD).unwrap();
    let rows: Vec<(usize, usize)> = tree
        .folds(GO_MOD)
        .iter()
        .map(|f| (f.start_row, f.end_row))
        .collect();
    assert_eq!(rows, [(6, 9)]);
    let tree = SyntaxTree::parse(Language::GoWork, GO_WORK).unwrap();
    let rows: Vec<(usize, usize)> = tree
        .folds(GO_WORK)
        .iter()
        .map(|f| (f.start_row, f.end_row))
        .collect();
    assert_eq!(rows, [(2, 5)]);
}

#[test]
fn interfaces_and_methods_mark_their_relations() {
    assert_eq!(super_via(Language::Go), Some(SuperVia::Supertypes));
    assert_eq!(super_via(Language::GoMod), None);
    let tree = SyntaxTree::parse(Language::Go, SHAPES).unwrap();
    let seen: Vec<(Role, String, Option<String>)> = tree
        .declarations(SHAPES)
        .into_iter()
        .map(|d| {
            assert_eq!(&SHAPES[d.name_range.clone()], d.name);
            (d.role, d.name, d.container.map(|c| SHAPES[c].to_string()))
        })
        .collect();
    let d = |role, name: &str, container: Option<&str>| {
        (role, name.to_string(), container.map(str::to_string))
    };
    assert_eq!(
        seen,
        [
            d(Role::Type, "Shape", None),
            d(Role::Member, "Area", Some("Shape")),
            d(Role::Inheriting, "Area", Some("Square")),
            d(Role::Inheriting, "String", Some("Square")),
            d(Role::Inheriting, "Add", Some("Canvas")),
        ]
    );
    let shape = SHAPES.find("Shape interface").unwrap();
    let member = tree.member_named(SHAPES, shape, "Area").unwrap();
    assert_eq!(member.role, Role::Member);
}

fn complete(text: &str) -> String {
    let caret = text.find('|').expect("a caret");
    let text = text.replacen('|', "", 1);
    let tree = SyntaxTree::parse(Language::Go, &text);
    let edit =
        complete_statement(Language::Go, &text, tree.as_ref(), caret, "\t").expect("an edit");
    let mut out = text.clone();
    let inserted = format!("{}|{}", &edit.text[..edit.caret], &edit.text[edit.caret..]);
    out.replace_range(edit.range, &inserted);
    out
}

#[test]
fn complete_statement_gives_heads_a_body_and_ends_no_statement() {
    for (before, after) in [
        // A head takes its body.
        ("package p\nfunc f()|", "package p\nfunc f() {\n\t|\n}"),
        (
            "package p\nfunc f(a int|",
            "package p\nfunc f(a int) {\n\t|\n}",
        ),
        (
            "package p\nfunc f() {\n\tif x > 1|\n}",
            "package p\nfunc f() {\n\tif x > 1 {\n\t\t|\n\t}\n}",
        ),
        (
            "package p\nfunc f() {\n\tfor i := range xs|\n}",
            "package p\nfunc f() {\n\tfor i := range xs {\n\t\t|\n\t}\n}",
        ),
        (
            "package p\nfunc f() {\n\tswitch v|\n}",
            "package p\nfunc f() {\n\tswitch v {\n\t\t|\n\t}\n}",
        ),
        (
            "package p\ntype S struct|",
            "package p\ntype S struct {\n\t|\n}",
        ),
        // A statement ends nothing: closed, else the line below.
        (
            "package p\nfunc f() {\n\tfmt.Println(\"a|\n}",
            "package p\nfunc f() {\n\tfmt.Println(\"a\")|\n}",
        ),
        (
            "package p\nfunc f() {\n\tx := 1|\n}",
            "package p\nfunc f() {\n\tx := 1\n\t|\n}",
        ),
        // A line ending in `{` or a group's `(` opens a line inside.
        ("package p\nimport (|", "package p\nimport (\n\t|\n)"),
    ] {
        assert_eq!(complete(before), after, "{before:?}");
    }
}

#[test]
fn a_list_item_takes_its_comma() {
    let before = "package p\nvar x = []int{\n\t1|\n}\n";
    assert_eq!(complete(before), "package p\nvar x = []int{\n\t1,|\n}\n");
}

#[test]
fn enter_after_a_case_goes_in() {
    use weep_syntax::indent::{after_line, Step};
    assert_eq!(after_line(Language::Go, "\tcase *Square:"), Step::Deeper);
    assert_eq!(
        after_line(Language::Go, "\tcase 1, 2: // two"),
        Step::Deeper
    );
    assert_eq!(after_line(Language::Go, "\tdefault:"), Step::Deeper);
    assert_eq!(after_line(Language::Go, "end:"), Step::Same);
    assert_eq!(after_line(Language::Go, "\tx := m[\"a:\"]"), Step::Same);
}
