//! The tests a C++ file declares with GoogleTest's or Catch2's macros,
//! read off tree-sitter-cpp's tree (parsed without the preprocessor), and
//! the files it includes. For the gutter's run icons, as `testcalls` does
//! for JavaScript's `describe` and `it`.
//!
//! - GoogleTest: `TEST`, `TEST_F`, `TEST_P`, `TYPED_TEST`, `TYPED_TEST_P`
//!   (and `GTEST_TEST`). One macro holds the suite and the test; the call
//!   is one test whose title is GoogleTest's full name, `Suite.Name`, with
//!   no group above it. A parameterised or typed test's names at run time
//!   are in its pattern (`.*/Suite\.Name/.*` for a `TEST_P`). A fixture
//!   class (deriving from `Test`, `TestWithParam` or
//!   `WithParamInterface`) that a test of the file names is a group
//!   titled by the class, standing for all of its tests. `DISABLED_` in a
//!   name is a skipped test.
//! - Catch2: `TEST_CASE`, `TEST_CASE_METHOD`, `SCENARIO`,
//!   `SCENARIO_METHOD` and the template cases (whose names at run time,
//!   `name - int`, are in the pattern), each a test titled by its name;
//!   `SECTION`, `GIVEN`, `WHEN`, `THEN` and their `AND_` forms inside one,
//!   titled as Catch2 names them (`Given: a vector`), under it. A case or
//!   section with sections in it is a group. The `CATCH_`-prefixed forms
//!   are the same. A case tagged hidden (`[.]`) is skipped.
//!
//! tree-sitter-cpp reads `TEST(Suite, Name) { ... }` as a function
//! definition, `TEST_CASE("name") { ... }` as a call statement followed by
//! a block, and a template case's type list as an error; each shape is
//! read.

use crate::testcalls::TestCall;
use std::ops::Range;
use tree_sitter::Node;

/// GoogleTest's macros, with the pattern of the names their tests have
/// at run time, from the suite and the name (each already escaped).
const GTEST: [&str; 6] = [
    "TEST",
    "TEST_F",
    "TEST_P",
    "TYPED_TEST",
    "TYPED_TEST_P",
    "GTEST_TEST",
];

/// The pattern of a GoogleTest macro's tests' names, where it is not the
/// name as written.
fn gtest_pattern(macro_name: &str, suite: &str, name: &str) -> Option<String> {
    let (s, n) = (escape(suite), escape(name));
    match macro_name {
        "TEST_P" => Some(format!(".*/{s}\\.{n}/.*")),
        "TYPED_TEST" => Some(format!("{s}/.*\\.{n}")),
        "TYPED_TEST_P" => Some(format!(".*/{s}/.*\\.{n}")),
        _ => None,
    }
}

/// The macros that use a fixture class.
const FIXTURED: [&str; 4] = ["TEST_F", "TEST_P", "TYPED_TEST", "TYPED_TEST_P"];

/// The bases that make a class a GoogleTest fixture.
const FIXTURE_BASES: [&str; 3] = ["Test", "TestWithParam", "WithParamInterface"];

/// What a Catch2 macro is (the `CATCH_` prefix taken off).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Catch2 {
    Case,
    /// A template case: its names go on with ` - <type>`.
    Template,
    /// A section, its name after Catch2's prefix for the macro.
    Section(&'static str),
}

fn catch2_macro(name: &str) -> Option<(Catch2, &'static str)> {
    let name = name.strip_prefix("CATCH_").unwrap_or(name);
    Some(match name {
        "TEST_CASE" | "TEST_CASE_METHOD" | "METHOD_AS_TEST_CASE" => (Catch2::Case, ""),
        "SCENARIO" | "SCENARIO_METHOD" => (Catch2::Case, "Scenario: "),
        "TEMPLATE_TEST_CASE"
        | "TEMPLATE_TEST_CASE_SIG"
        | "TEMPLATE_TEST_CASE_METHOD"
        | "TEMPLATE_TEST_CASE_METHOD_SIG"
        | "TEMPLATE_PRODUCT_TEST_CASE"
        | "TEMPLATE_PRODUCT_TEST_CASE_SIG"
        | "TEMPLATE_PRODUCT_TEST_CASE_METHOD"
        | "TEMPLATE_PRODUCT_TEST_CASE_METHOD_SIG"
        | "TEMPLATE_LIST_TEST_CASE"
        | "TEMPLATE_LIST_TEST_CASE_METHOD" => (Catch2::Template, ""),
        "SECTION" => (Catch2::Section(""), ""),
        "GIVEN" => (Catch2::Section("Given: "), ""),
        "AND_GIVEN" => (Catch2::Section("And given: "), ""),
        "WHEN" => (Catch2::Section("When: "), ""),
        "AND_WHEN" => (Catch2::Section("And when: "), ""),
        "THEN" => (Catch2::Section("Then: "), ""),
        "AND_THEN" => (Catch2::Section("And: "), ""),
        _ => return None,
    })
}

/// `text` with every character a regular expression reads as its own
/// escaped (as `testcalls` escapes).
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\^$.*+?()[]{}|/-".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// One macro found, before the parents are known.
struct Head {
    call: TestCall,
    /// The block it stands before; a section inside is its own.
    body: Option<Range<usize>>,
    /// A Catch2 case or section, which can hold sections.
    holds: bool,
    section: bool,
}

/// The test calls of a C++ file, in source order, a group before what is
/// in it.
pub(crate) fn test_calls(root: Node<'_>, text: &str) -> Vec<TestCall> {
    let mut heads: Vec<Head> = Vec::new();
    let mut fixtures: Vec<(String, Range<usize>, Range<usize>)> = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "function_definition" => heads.extend(gtest_definition(node, text)),
            "call_expression" => heads.extend(call(node, text)),
            "identifier" => heads.extend(loose(node, text)),
            "class_specifier" | "struct_specifier" => fixtures.extend(fixture(node, text)),
            _ => {}
        }
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        stack.extend(children.into_iter().rev());
    }
    // A fixture class is a group where a test of the file uses it.
    let used: Vec<String> = heads
        .iter()
        .filter_map(|h| {
            let name = &text[h.call.name_range.clone()];
            FIXTURED
                .contains(&name)
                .then(|| h.call.title.split('.').next().unwrap_or("").to_string())
        })
        .collect();
    for (title, name_range, range) in fixtures {
        if used.contains(&title) {
            heads.push(Head {
                call: TestCall {
                    group: true,
                    title,
                    pattern: None,
                    name_range,
                    range,
                    parent: None,
                    skipped: false,
                    only: false,
                },
                body: None,
                holds: false,
                section: false,
            });
        }
    }
    heads.sort_by_key(|h| (h.call.name_range.start, h.call.range.start));
    // A section's parent: the nearest case or section whose block holds
    // it. Anything else stands alone; a section outside a case is none.
    let mut out: Vec<TestCall> = Vec::new();
    let mut open: Vec<(usize, Range<usize>)> = Vec::new();
    for head in heads {
        let at = head.call.name_range.start;
        open.retain(|(_, body)| body.contains(&at));
        let parent = open.last().map(|(ix, _)| *ix);
        if head.section && parent.is_none() {
            continue;
        }
        if !head.section {
            open.clear();
        }
        let mut call = head.call;
        call.parent = if head.section { parent } else { None };
        if let Some(p) = call.parent {
            out[p].group = true;
            call.skipped |= out[p].skipped;
        }
        out.push(call);
        if let (true, Some(body)) = (head.holds, head.body) {
            open.push((out.len() - 1, body));
        }
    }
    out
}

/// A GoogleTest test of two names, from the macro's name node and its
/// arguments' text.
fn gtest_head(
    name: Node<'_>,
    args: &[&str],
    text: &str,
    whole: Range<usize>,
    body: Option<Range<usize>>,
) -> Option<Head> {
    let macro_name = &text[name.byte_range()];
    if !GTEST.contains(&macro_name) {
        return None;
    }
    let [suite, test] = args else { return None };
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !(word(suite) && word(test)) {
        return None;
    }
    Some(Head {
        call: TestCall {
            group: false,
            title: format!("{suite}.{test}"),
            pattern: gtest_pattern(macro_name, suite, test),
            name_range: name.byte_range(),
            range: whole,
            parent: None,
            skipped: suite.starts_with("DISABLED_") || test.starts_with("DISABLED_"),
            only: false,
        },
        body,
        holds: false,
        section: false,
    })
}

/// `TEST(Suite, Name) { ... }` read as a function definition.
fn gtest_definition(node: Node<'_>, text: &str) -> Option<Head> {
    let declarator = node.child_by_field_name("declarator")?;
    if declarator.kind() != "function_declarator" {
        return None;
    }
    let name = declarator.child_by_field_name("declarator")?;
    if name.kind() != "identifier" {
        return None;
    }
    let parameters = declarator.child_by_field_name("parameters")?;
    let mut cursor = parameters.walk();
    let args: Vec<&str> = parameters
        .named_children(&mut cursor)
        .map(|p| text[p.byte_range()].trim())
        .collect();
    let body = node.child_by_field_name("body").map(|b| b.byte_range());
    gtest_head(name, &args, text, node.byte_range(), body)
}

/// The block after a call statement (`TEST_CASE("x") { ... }`).
fn block_after(node: Node<'_>) -> Option<Node<'_>> {
    let statement = node
        .parent()
        .filter(|p| p.kind() == "expression_statement")?;
    let next = statement.next_named_sibling()?;
    (next.kind() == "compound_statement").then_some(next)
}

/// A string literal's text (`"a" "b"` joined, a raw string's inside, the
/// common escapes read).
fn literal(node: Node<'_>, text: &str) -> Option<String> {
    match node.kind() {
        "string_literal" => {
            let source = &text[node.byte_range()];
            let inner = source.strip_prefix('"')?.strip_suffix('"')?;
            Some(unescaped(inner))
        }
        "raw_string_literal" => {
            let source = &text[node.byte_range()];
            let open = source.find('(')?;
            let close = source.rfind(')')?;
            Some(source.get(open + 1..close)?.to_string())
        }
        "concatenated_string" => {
            let mut cursor = node.walk();
            let parts: Option<Vec<String>> = node
                .named_children(&mut cursor)
                .map(|n| literal(n, text))
                .collect();
            Some(parts?.concat())
        }
        _ => None,
    }
}

fn unescaped(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// A Catch2 case or section from its macro's name node and its
/// arguments' string literals (the name, then a case's tags).
fn catch2_head(
    name: Node<'_>,
    strings: &[String],
    text: &str,
    whole: Range<usize>,
    body: Option<Range<usize>>,
) -> Option<Head> {
    let (kind, prefix) = catch2_macro(&text[name.byte_range()])?;
    let own = strings.first()?;
    let (title, pattern, section) = match kind {
        Catch2::Case => (format!("{prefix}{own}"), None, false),
        Catch2::Template => (own.clone(), Some(format!("{} \\- .*", escape(own))), false),
        Catch2::Section(prefix) => (format!("{prefix}{}", own.trim()), None, true),
    };
    let hidden = !section
        && strings
            .get(1)
            .is_some_and(|tags| tags.contains("[.") || tags.contains("[!hide]"));
    Some(Head {
        call: TestCall {
            group: false,
            title,
            pattern,
            name_range: name.byte_range(),
            range: whole.start..body.as_ref().map_or(whole.end, |b| b.end),
            parent: None,
            skipped: hidden,
            only: false,
        },
        body,
        holds: true,
        section,
    })
}

/// A macro read as a call: Catch2's (`TEST_CASE("x")` before its block),
/// or GoogleTest's where the grammar took it so.
fn call(node: Node<'_>, text: &str) -> Option<Head> {
    let name = node.child_by_field_name("function")?;
    if name.kind() != "identifier" {
        return None;
    }
    let arguments = node.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    let args: Vec<Node> = arguments.named_children(&mut cursor).collect();
    let body = block_after(node).map(|b| b.byte_range());
    let words: Vec<&str> = args.iter().map(|a| text[a.byte_range()].trim()).collect();
    if let Some(head) = gtest_head(name, &words, text, node.byte_range(), body.clone()) {
        return Some(head);
    }
    let strings: Vec<String> = args.iter().filter_map(|a| literal(*a, text)).collect();
    catch2_head(name, &strings, text, node.byte_range(), body)
}

/// A Catch2 macro the grammar could not read as a call (a template case's
/// type list): its name and the string literals after it.
fn loose(node: Node<'_>, text: &str) -> Option<Head> {
    let parent = node.parent()?;
    if parent.kind() != "ERROR" {
        return None;
    }
    catch2_macro(&text[node.byte_range()])?;
    let mut strings = Vec::new();
    let mut end = node.end_byte();
    let mut at = node.next_named_sibling();
    while let Some(sibling) = at {
        match sibling.kind() {
            "string_literal" | "raw_string_literal" | "concatenated_string" => {
                strings.extend(literal(sibling, text));
                end = sibling.end_byte();
            }
            // A `_METHOD`'s class.
            "identifier" | "type_identifier" if strings.is_empty() => {}
            _ => break,
        }
        at = sibling.next_named_sibling();
    }
    catch2_head(node, &strings, text, node.start_byte()..end, None)
}

/// A GoogleTest fixture class: its name, the name's range and the class's.
fn fixture(node: Node<'_>, text: &str) -> Option<(String, Range<usize>, Range<usize>)> {
    let name = node.child_by_field_name("name")?;
    let mut cursor = node.walk();
    let bases = node
        .named_children(&mut cursor)
        .find(|c| c.kind() == "base_class_clause")?;
    let mut stack = vec![bases];
    let mut found = false;
    while let Some(n) = stack.pop() {
        if n.kind() == "type_identifier" && FIXTURE_BASES.contains(&&text[n.byte_range()]) {
            found = true;
            break;
        }
        let mut cursor = n.walk();
        stack.extend(n.named_children(&mut cursor));
    }
    found.then(|| {
        (
            text[name.byte_range()].to_string(),
            name.byte_range(),
            node.byte_range(),
        )
    })
}

/// The files a C or C++ file includes (`#include <x>` and `"x"`), in
/// source order, `#if` blocks and all.
pub(crate) fn includes(root: Node<'_>, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.kind() == "preproc_include" {
            if let Some(path) = node.child_by_field_name("path") {
                let source = text[path.byte_range()].trim();
                let inner = source
                    .strip_prefix('<')
                    .and_then(|s| s.strip_suffix('>'))
                    .or_else(|| source.strip_prefix('"').and_then(|s| s.strip_suffix('"')));
                out.extend(inner.map(str::to_string));
            }
            continue;
        }
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        stack.extend(children.into_iter().rev());
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::structure::SyntaxTree;
    use crate::testcalls::titles;
    use crate::Language;

    /// Each call as `kind path [/pattern/] [skipped]`, the path's titles
    /// parted by ` > `, and the text its icon stands on.
    fn seen(text: &str) -> Vec<String> {
        let tree = SyntaxTree::parse(Language::Cpp, text).unwrap();
        let calls = tree.test_calls(text);
        calls
            .iter()
            .enumerate()
            .map(|(i, call)| {
                let path: Vec<&str> = titles(&calls, i).into_iter().map(|(t, _)| t).collect();
                let mut line = format!(
                    "{} {} @{}",
                    if call.group { "group" } else { "test" },
                    path.join(" > "),
                    &text[call.name_range.clone()]
                );
                if let Some(pattern) = &call.pattern {
                    line.push_str(&format!(" /{pattern}/"));
                }
                if call.skipped {
                    line.push_str(" skipped");
                }
                assert!(call.range.start <= call.name_range.start, "{line}");
                assert!(call.range.end >= call.name_range.end, "{line}");
                line
            })
            .collect()
    }

    #[test]
    fn googletest_macros_are_tests_named_suite_dot_name() {
        let cases: &[(&str, &[&str])] = &[
            ("TEST(Math, Adds) { EXPECT_EQ(1, 1); }", &["test Math.Adds @TEST"]),
            (
                "namespace ns {\nTEST(Inner, One)\n{\n  int x = 1;\n}\n}",
                &["test Inner.One @TEST"],
            ),
            ("TEST(Math, DISABLED_Off) {}", &["test Math.DISABLED_Off @TEST skipped"]),
            (
                "TEST_P(P, Even) {}",
                &[r"test P.Even @TEST_P /.*/P\.Even/.*/"],
            ),
            (
                "TYPED_TEST(Ty, Zero) {}\nTYPED_TEST_P(TyP, Works) {}",
                &[
                    r"test Ty.Zero @TYPED_TEST /Ty/.*\.Zero/",
                    r"test TyP.Works @TYPED_TEST_P /.*/TyP/.*\.Works/",
                ],
            ),
            // A fixture class a test uses is a group; one no test uses is not.
            (
                "class Fix : public ::testing::Test {};\nclass Lone : public testing::Test {};\n\
                 TEST_F(Fix, Str) { EXPECT_STREQ(\"a\", \"b\"); }\n\
                 template <typename T> class Ty : public ::testing::TestWithParam<T> {};\nTEST_P(Ty, A) {}",
                &[
                    "group Fix @Fix",
                    "test Fix.Str @TEST_F",
                    "group Ty @Ty",
                    r"test Ty.A @TEST_P /.*/Ty\.A/.*/",
                ],
            ),
            // Not a test: a call of another name, a macro of other arguments.
            (
                "int add(int a, int b) { return a + b; }\nINSTANTIATE_TEST_SUITE_P(Nums, P, ::testing::Values(2, 3));\n\
                 void f() { TEST(1, \"x\"); }",
                &[],
            ),
        ];
        for (text, want) in cases {
            assert_eq!(seen(text), *want, "{text}");
        }
    }

    #[test]
    fn catch2_cases_hold_their_sections() {
        let cases: &[(&str, &[&str])] = &[
            (
                "TEST_CASE(\"adds\", \"[math]\") { REQUIRE(1 == 1); }",
                &["test adds @TEST_CASE"],
            ),
            (
                "TEST_CASE(\"sections\") {\n  SECTION(\"one\") { REQUIRE(1 == 1); }\n  SECTION(\"two\") {\n    \
                 SECTION(\"deep\") { REQUIRE(1 == 2); }\n  }\n}\nTEST_CASE(\"after\") {}",
                &[
                    "group sections @TEST_CASE",
                    "test sections > one @SECTION",
                    "group sections > two @SECTION",
                    "test sections > two > deep @SECTION",
                    "test after @TEST_CASE",
                ],
            ),
            (
                "SCENARIO(\"vectors\") {\n  GIVEN(\"a vector\") {\n    WHEN(\"pushed\") { THEN(\"grows\") { REQUIRE(true); } }\n  \
                 AND_WHEN(\"popped\") {}\n  }\n}",
                &[
                    "group Scenario: vectors @SCENARIO",
                    "group Scenario: vectors > Given: a vector @GIVEN",
                    "group Scenario: vectors > Given: a vector > When: pushed @WHEN",
                    "test Scenario: vectors > Given: a vector > When: pushed > Then: grows @THEN",
                    "test Scenario: vectors > Given: a vector > And when: popped @AND_WHEN",
                ],
            ),
            (
                "TEST_CASE_METHOD(Fixture, \"method case\", \"[m]\") { SECTION(\"s\") {} }\n\
                 TEST_CASE(\"hidden\", \"[.][slow]\") {}\nCATCH_TEST_CASE(\"prefixed\") {}\n\
                 TEST_CASE(\"a \\\"quoted\\\" \" \"name\") {}",
                &[
                    "group method case @TEST_CASE_METHOD",
                    "test method case > s @SECTION",
                    "test hidden @TEST_CASE skipped",
                    "test prefixed @CATCH_TEST_CASE",
                    "test a \"quoted\" name @TEST_CASE",
                ],
            ),
            // A template case's type list is an error to the grammar; the
            // case after it is still read.
            (
                "TEMPLATE_TEST_CASE(\"tmpl\", \"[t]\", int, float) { REQUIRE(TestType(0) == 0); }\n\
                 TEST_CASE(\"throws\") { throw 1; }",
                &[r"test tmpl @TEMPLATE_TEST_CASE /tmpl \- .*/", "test throws @TEST_CASE"],
            ),
            // A section outside a case, an unnamed case, a dynamic section:
            // nothing to run by name.
            (
                "void f() { SECTION(\"loose\") {} }\nTEST_CASE() {}\nTEST_CASE(\"d\") { DYNAMIC_SECTION(\"n\" << 1) {} }",
                &["test d @TEST_CASE"],
            ),
        ];
        for (text, want) in cases {
            assert_eq!(seen(text), *want, "{text}");
        }
    }

    #[test]
    fn includes_are_the_files_imports() {
        let text = "#include <gtest/gtest.h>\n#include \"local/fixture.h\"\n#if X\n#include <catch2/catch_all.hpp>\n#endif\n\
                    #define Y 1\nint main() {}\n";
        let tree = SyntaxTree::parse(Language::Cpp, text).unwrap();
        assert_eq!(
            tree.imports(text),
            ["gtest/gtest.h", "local/fixture.h", "catch2/catch_all.hpp"]
        );
        // C reads no tests and no imports: the frameworks are C++'s.
        let c = SyntaxTree::parse(Language::C, text).unwrap();
        assert!(c.imports(text).is_empty());
        assert!(c.test_calls("TEST(A, B) {}").is_empty());
    }
}
