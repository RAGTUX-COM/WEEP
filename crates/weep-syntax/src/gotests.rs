//! Go's tests for the gutter (the Go pack's rung 3, `docs/go.md`): the
//! functions `go test` runs, read off tree-sitter-go's tree as `go test`
//! finds them, and the subtests a test names with a literal.
//!
//! - A top-level function (not a method, no type parameters) named
//!   `TestX(t *testing.T)`, `BenchmarkX(b *testing.B)`, `FuzzX(f
//!   *testing.F)` or `ExampleX()` (no parameters, no results), where the
//!   name's next char after the prefix is not a lower-case letter (the
//!   `testing` package's rule: `Testable` is no test). `TestMain` takes a
//!   `*testing.M` and is none.
//! - Inside a test or a benchmark, a call `<x>.Run("name", ...)` whose
//!   first argument is a string literal: a subtest (a sub-benchmark),
//!   under the call or the function it is in. A name built at run time
//!   (`t.Run(tc.name, ...)`, a table's rows) has no icon: the run's tree
//!   names those.
//!
//! The file being a `_test.go` file of a module is the runner's to say
//! (`weep_run::testing::go`); the tree only shows the shapes.

use crate::testcalls::TestCall;
use tree_sitter::Node;

/// What a top-level function is to `go test`, by its name and signature.
fn kind(function: Node<'_>, text: &str) -> Option<&'static str> {
    if function.kind() != "function_declaration"
        || function.child_by_field_name("type_parameters").is_some()
    {
        return None;
    }
    let name = &text[function.child_by_field_name("name")?.byte_range()];
    let (prefix, wants) = [
        ("Test", Some("testing.T")),
        ("Benchmark", Some("testing.B")),
        ("Fuzz", Some("testing.F")),
        ("Example", None),
    ]
    .into_iter()
    .find(|(p, _)| name.starts_with(p))?;
    if name[prefix.len()..]
        .chars()
        .next()
        .is_some_and(|c| c.is_lowercase())
    {
        return None;
    }
    let params = function.child_by_field_name("parameters")?;
    let mut cursor = params.walk();
    let list: Vec<Node> = params
        .named_children(&mut cursor)
        .filter(|n| n.kind() == "parameter_declaration")
        .collect();
    match wants {
        None => {
            (list.is_empty() && function.child_by_field_name("result").is_none()).then_some(prefix)
        }
        Some(wants) => {
            let [one] = list.as_slice() else {
                return None;
            };
            // `a, b *testing.T` is two parameters.
            let mut names = one.walk();
            if one.children_by_field_name("name", &mut names).count() > 1 {
                return None;
            }
            let ty = one.child_by_field_name("type")?;
            let shown: String = text[ty.byte_range()]
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            (shown == format!("*{wants}")).then_some(prefix)
        }
    }
}

/// The text of a Go string literal: a raw string's as it is, an
/// interpreted one's with its common escapes; `None` for anything else
/// or an escape not read here.
fn literal(node: Node<'_>, text: &str) -> Option<String> {
    let source = &text[node.byte_range()];
    match node.kind() {
        "raw_string_literal" => Some(source.strip_prefix('`')?.strip_suffix('`')?.to_string()),
        "interpreted_string_literal" => {
            let inner = source.strip_prefix('"')?.strip_suffix('"')?;
            let mut out = String::new();
            let mut chars = inner.chars();
            while let Some(c) = chars.next() {
                if c != '\\' {
                    out.push(c);
                    continue;
                }
                out.push(match chars.next()? {
                    'n' => '\n',
                    't' => '\t',
                    '\\' => '\\',
                    '"' => '"',
                    '\'' => '\'',
                    _ => return None,
                });
            }
            Some(out)
        }
        _ => None,
    }
}

/// `<x>.Run("name", f)`: the `Run` field's range and the name.
fn run_call(call: Node<'_>, text: &str) -> Option<(std::ops::Range<usize>, String)> {
    let function = call.child_by_field_name("function")?;
    if function.kind() != "selector_expression" {
        return None;
    }
    let field = function.child_by_field_name("field")?;
    if &text[field.byte_range()] != "Run" {
        return None;
    }
    let arguments = call.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    let args: Vec<Node> = arguments.named_children(&mut cursor).collect();
    if args.len() != 2 {
        return None;
    }
    Some((field.byte_range(), literal(args[0], text)?))
}

/// The subtests under `node`, each under `parent` or the call it is in.
fn subtests(node: Node<'_>, text: &str, parent: usize, out: &mut Vec<TestCall>) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "call_expression" {
            if let Some((name_range, title)) = run_call(child, text) {
                out.push(TestCall {
                    group: false,
                    title,
                    pattern: None,
                    name_range,
                    range: child.byte_range(),
                    parent: Some(parent),
                    skipped: false,
                    only: false,
                });
                let at = out.len() - 1;
                subtests(child, text, at, out);
                continue;
            }
        }
        subtests(child, text, parent, out);
    }
}

/// The tests of a Go file's tree, in source order, a test before its
/// subtests.
pub(crate) fn test_calls(root: Node<'_>, text: &str) -> Vec<TestCall> {
    let mut out = Vec::new();
    let mut cursor = root.walk();
    for function in root.named_children(&mut cursor) {
        let Some(kind) = kind(function, text) else {
            continue;
        };
        let Some(name) = function.child_by_field_name("name") else {
            continue;
        };
        out.push(TestCall {
            group: false,
            title: text[name.byte_range()].to_string(),
            pattern: None,
            name_range: name.byte_range(),
            range: function.byte_range(),
            parent: None,
            skipped: false,
            only: false,
        });
        let at = out.len() - 1;
        if matches!(kind, "Test" | "Benchmark") {
            if let Some(body) = function.child_by_field_name("body") {
                subtests(body, text, at, &mut out);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::structure::SyntaxTree;
    use crate::Language;

    const FILE: &str = r#"package geo

import "testing"

func TestArea(t *testing.T) {
	t.Run("square", func(t *testing.T) {
		t.Run(`inner one`, func(t *testing.T) {})
	})
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {})
	}
	t.Run("a\tb", check)
}

func BenchmarkArea(b *testing.B) {
	b.Run("small", func(b *testing.B) {})
}

func ExampleArea() {}

func Example_suffix() {}

func FuzzArea(f *testing.F) {}

func TestMain(m *testing.M) {}

func Testable(t *testing.T) {}

func TestT[T any](t *testing.T) {}

func (s *S) TestMethod(t *testing.T) {}

func TestTwo(a, b *testing.T) {}

func ExampleWithResult() int { return 1 }

func helper(t *testing.T) {
	t.Run("not a test's", func(t *testing.T) {})
}
"#;

    #[test]
    fn go_tests_benchmarks_examples_fuzz_targets_and_literal_subtests() {
        let tree = SyntaxTree::parse(Language::Go, FILE).unwrap();
        let calls = tree.test_calls(FILE);
        let shown: Vec<(String, Option<usize>, String)> = calls
            .iter()
            .map(|c| {
                (
                    c.title.clone(),
                    c.parent,
                    FILE[c.name_range.clone()].to_string(),
                )
            })
            .collect();
        let expect = |t: &str, p: Option<usize>, n: &str| (t.to_string(), p, n.to_string());
        assert_eq!(
            shown,
            [
                expect("TestArea", None, "TestArea"),
                expect("square", Some(0), "Run"),
                expect("inner one", Some(1), "Run"),
                expect("a\tb", Some(0), "Run"),
                expect("BenchmarkArea", None, "BenchmarkArea"),
                expect("small", Some(4), "Run"),
                expect("ExampleArea", None, "ExampleArea"),
                expect("Example_suffix", None, "Example_suffix"),
                expect("FuzzArea", None, "FuzzArea"),
            ]
        );
        assert!(calls.iter().all(|c| !c.group));
        assert_eq!(
            crate::testcalls::titles(&calls, 2)
                .iter()
                .map(|(t, _)| *t)
                .collect::<Vec<_>>(),
            ["TestArea", "square", "inner one"]
        );
        assert!(crate::testcalls::reads(Language::Go));
        assert!(tree.imports(FILE).is_empty());
    }
}
