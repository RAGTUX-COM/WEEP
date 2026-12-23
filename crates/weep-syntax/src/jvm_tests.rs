//! The tests a Java or Kotlin file declares, read off the tree (the Java
//! and Kotlin pack's rung 3, `docs/java.md`, "Rung 3: tests"): for the
//! gutter's run icons, as `dotnettests` does for C#'s attributes.
//!
//! - A test is a method (Java) or a function (Kotlin) of a class that
//!   carries one of JUnit 5's `Test`, `ParameterizedTest`, `RepeatedTest`,
//!   `TestFactory` and `TestTemplate`, JUnit 4's and TestNG's `Test`, or
//!   `kotlin.test`'s `Test` (by the annotation's last name, qualified or
//!   not: `@Test`, `@org.junit.jupiter.api.Test`). Its title is its name as
//!   the build tools' filters take it (a Kotlin name in backticks without
//!   them).
//! - A group is a class with a test in it, at any depth: an outermost
//!   class titled by its full name with the file's package
//!   (`demo.CalcTest`), a class inside another by its own name (JUnit 5's
//!   `@Nested` inner classes, JUnit 4's static nested ones), as the JVM
//!   names it `demo.CalcTest$Negative` for the runner.
//! - Skipped: JUnit 5's `Disabled`, JUnit 4's and `kotlin.test`'s
//!   `Ignore` beside the test, TestNG's `@Test(enabled = false)`.
//!
//! Which build tool runs them, and whether the file is a test source at
//! all, is the runner's to say (`weep_run::testing::gradle`, `surefire`).

use crate::testcalls::TestCall;
use tree_sitter::Node;

/// The annotations that make a method a test, by their last name.
const TEST_ANNOTATIONS: [&str; 5] = [
    "Test",
    "ParameterizedTest",
    "RepeatedTest",
    "TestFactory",
    "TestTemplate",
];

fn named(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

/// An annotation's last name (`Test` of `@org.junit.jupiter.api.Test`)
/// and its whole text.
type Annotation = (String, String);

/// What a declaration's annotations say: whether it is a test, whether
/// skipped.
fn marks(annotations: &[Annotation]) -> (bool, bool) {
    let test = annotations
        .iter()
        .any(|(name, _)| TEST_ANNOTATIONS.contains(&name.as_str()));
    let skipped = annotations.iter().any(|(name, text)| {
        matches!(name.as_str(), "Disabled" | "Ignore")
            || (name == "Test" && {
                let squeezed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
                squeezed.contains("enabled=false")
            })
    });
    (test, skipped)
}

fn last_name(text: &str) -> String {
    text.rsplit('.').next().unwrap_or(text).trim().to_string()
}

fn group_call(name: Node<'_>, item: Node<'_>, title: String, parent: Option<usize>) -> TestCall {
    TestCall {
        group: true,
        title,
        pattern: None,
        name_range: name.byte_range(),
        range: item.byte_range(),
        parent,
        skipped: false,
        only: false,
    }
}

fn test_call(
    name: Node<'_>,
    item: Node<'_>,
    title: &str,
    parent: Option<usize>,
    skipped: bool,
) -> TestCall {
    TestCall {
        group: false,
        title: title.to_string(),
        pattern: None,
        name_range: name.byte_range(),
        range: item.byte_range(),
        parent,
        skipped,
        only: false,
    }
}

fn joined(package: &str, name: &str) -> String {
    if package.is_empty() {
        name.to_string()
    } else {
        format!("{package}.{name}")
    }
}

// ---- Java ------------------------------------------------------------------------------

/// Java's tests: annotated methods of classes, nested classes as groups.
pub(crate) fn java(root: Node<'_>, text: &str) -> Vec<TestCall> {
    let mut out = Vec::new();
    let package = named(root)
        .into_iter()
        .find(|n| n.kind() == "package_declaration")
        .and_then(|p| {
            named(p)
                .into_iter()
                .find(|n| matches!(n.kind(), "identifier" | "scoped_identifier"))
        })
        .map(|n| text[n.byte_range()].to_string())
        .unwrap_or_default();
    for child in named(root) {
        if child.kind() == "class_declaration" {
            java_class(child, text, Some(&package), None, &mut out);
        }
    }
    out
}

fn java_annotations(declaration: Node<'_>, text: &str) -> Vec<Annotation> {
    let Some(modifiers) = named(declaration)
        .into_iter()
        .find(|n| n.kind() == "modifiers")
    else {
        return Vec::new();
    };
    named(modifiers)
        .into_iter()
        .filter(|n| matches!(n.kind(), "marker_annotation" | "annotation"))
        .filter_map(|a| {
            let name = a.child_by_field_name("name")?;
            Some((
                last_name(&text[name.byte_range()]),
                text[a.byte_range()].to_string(),
            ))
        })
        .collect()
}

/// A class's tests and nested classes; `package` for an outermost class
/// (its title is then its full name).
fn java_class(
    class: Node<'_>,
    text: &str,
    package: Option<&str>,
    parent: Option<usize>,
    out: &mut Vec<TestCall>,
) {
    let (Some(name), Some(body)) = (
        class.child_by_field_name("name"),
        class.child_by_field_name("body"),
    ) else {
        return;
    };
    let own = &text[name.byte_range()];
    let title = match package {
        Some(package) => joined(package, own),
        None => own.to_string(),
    };
    out.push(group_call(name, class, title, parent));
    let at = out.len() - 1;
    for member in named(body) {
        match member.kind() {
            "method_declaration" => {
                let (test, skipped) = marks(&java_annotations(member, text));
                if let (true, Some(method)) = (test, member.child_by_field_name("name")) {
                    let title = &text[method.byte_range()];
                    out.push(test_call(method, member, title, Some(at), skipped));
                }
            }
            "class_declaration" => java_class(member, text, None, Some(at), out),
            _ => {}
        }
    }
    if out.len() == at + 1 {
        out.pop();
    }
}

// ---- Kotlin ----------------------------------------------------------------------------

/// Kotlin's tests: annotated functions of classes, nested and inner
/// classes as groups.
pub(crate) fn kotlin(root: Node<'_>, text: &str) -> Vec<TestCall> {
    let mut out = Vec::new();
    let package = named(root)
        .into_iter()
        .find(|n| n.kind() == "package_header")
        .and_then(|p| {
            named(p)
                .into_iter()
                .find(|n| matches!(n.kind(), "qualified_identifier" | "identifier"))
        })
        .map(|n| text[n.byte_range()].to_string())
        .unwrap_or_default();
    for child in named(root) {
        if child.kind() == "class_declaration" {
            kotlin_class(child, text, Some(&package), None, &mut out);
        }
    }
    out
}

fn kotlin_annotations(declaration: Node<'_>, text: &str) -> Vec<Annotation> {
    let Some(modifiers) = named(declaration)
        .into_iter()
        .find(|n| n.kind() == "modifiers")
    else {
        return Vec::new();
    };
    named(modifiers)
        .into_iter()
        .filter(|n| n.kind() == "annotation")
        .filter_map(|a| {
            let inner = named(a).into_iter().next()?;
            let user_type = match inner.kind() {
                "user_type" => inner,
                "constructor_invocation" => {
                    named(inner).into_iter().find(|n| n.kind() == "user_type")?
                }
                _ => return None,
            };
            Some((
                last_name(&text[user_type.byte_range()]),
                text[a.byte_range()].to_string(),
            ))
        })
        .collect()
}

/// A Kotlin declaration's name: the `name` field, else its first
/// identifier.
fn kotlin_name(node: Node<'_>) -> Option<Node<'_>> {
    node.child_by_field_name("name").or_else(|| {
        named(node)
            .into_iter()
            .find(|n| matches!(n.kind(), "identifier" | "simple_identifier"))
    })
}

/// A name without its backticks: `` `doubles two` `` as `doubles two`.
fn unticked(name: &str) -> &str {
    name.strip_prefix('`')
        .and_then(|n| n.strip_suffix('`'))
        .unwrap_or(name)
}

fn kotlin_class(
    class: Node<'_>,
    text: &str,
    package: Option<&str>,
    parent: Option<usize>,
    out: &mut Vec<TestCall>,
) {
    let Some(name) = kotlin_name(class) else {
        return;
    };
    let Some(body) = named(class).into_iter().find(|n| n.kind() == "class_body") else {
        return;
    };
    let own = unticked(&text[name.byte_range()]);
    let title = match package {
        Some(package) => joined(package, own),
        None => own.to_string(),
    };
    out.push(group_call(name, class, title, parent));
    let at = out.len() - 1;
    for member in named(body) {
        match member.kind() {
            "function_declaration" => {
                let (test, skipped) = marks(&kotlin_annotations(member, text));
                if let (true, Some(function)) = (test, kotlin_name(member)) {
                    let title = unticked(&text[function.byte_range()]);
                    out.push(test_call(function, member, title, Some(at), skipped));
                }
            }
            "class_declaration" => kotlin_class(member, text, None, Some(at), out),
            _ => {}
        }
    }
    if out.len() == at + 1 {
        out.pop();
    }
}

#[cfg(test)]
mod tests {
    use crate::structure::SyntaxTree;
    use crate::testcalls::{self, TestCall};
    use crate::Language;

    fn calls(language: Language, text: &str) -> Vec<TestCall> {
        SyntaxTree::parse(language, text).unwrap().test_calls(text)
    }

    /// Each call as (depth, title, group, skipped), and the text its icon
    /// stands on.
    fn shape(text: &str, calls: &[TestCall]) -> Vec<(usize, String, bool, bool, String)> {
        calls
            .iter()
            .map(|c| {
                let mut depth = 0;
                let mut up = c.parent;
                while let Some(p) = up {
                    depth += 1;
                    up = calls[p].parent;
                }
                (
                    depth,
                    c.title.clone(),
                    c.group,
                    c.skipped,
                    text[c.name_range.clone()].to_string(),
                )
            })
            .collect()
    }

    const JAVA: &str = r#"package demo.calc;

import org.junit.jupiter.api.*;
import org.junit.jupiter.params.ParameterizedTest;

class CalcTest {
    @Test
    void doubles() {}

    @ParameterizedTest
    @ValueSource(ints = {1, 2})
    void positive(int x) {}

    @Test
    @Disabled("not yet")
    void later() {}

    @org.junit.jupiter.api.RepeatedTest(3)
    void again() {}

    void helper() {}

    @Nested
    class Negative {
        @Test
        void halvesDown() {}
    }

    static class Empty {
        void nothing() {}
    }
}

class Plain {
    void none() {}
}

public class OldStyle {
    @org.junit.Test public void one() {}
    @org.junit.Ignore @org.junit.Test public void two() {}
    @Test(enabled = false) public void three() {}
}
"#;

    #[test]
    fn java_tests_are_annotated_methods_in_classes_nested_ones_groups() {
        assert!(testcalls::reads(Language::Java));
        let calls = calls(Language::Java, JAVA);
        let rows = |d: usize, t: &str, g: bool, s: bool, at: &str| {
            (d, t.to_string(), g, s, at.to_string())
        };
        assert_eq!(
            shape(JAVA, &calls),
            vec![
                rows(0, "demo.calc.CalcTest", true, false, "CalcTest"),
                rows(1, "doubles", false, false, "doubles"),
                rows(1, "positive", false, false, "positive"),
                rows(1, "later", false, true, "later"),
                rows(1, "again", false, false, "again"),
                rows(1, "Negative", true, false, "Negative"),
                rows(2, "halvesDown", false, false, "halvesDown"),
                rows(0, "demo.calc.OldStyle", true, false, "OldStyle"),
                rows(1, "one", false, false, "one"),
                rows(1, "two", false, true, "two"),
                rows(1, "three", false, true, "three"),
            ]
        );
        // No imports are read: the build file says the framework.
        let tree = SyntaxTree::parse(Language::Java, JAVA).unwrap();
        assert!(tree.imports(JAVA).is_empty());
    }

    #[test]
    fn a_java_file_with_no_package_or_no_test_has_its_own_names_or_none() {
        let text = "class T { @Test void a() {} }";
        let calls = calls(Language::Java, text);
        assert_eq!(calls[0].title, "T");
        assert_eq!(calls[1].title, "a");
        assert!(calls_none("class A { void b() {} }"));
    }

    fn calls_none(text: &str) -> bool {
        calls(Language::Java, text).is_empty()
    }

    const KOTLIN: &str = r#"package demo.sub

import org.junit.jupiter.api.Nested
import kotlin.test.Test
import kotlin.test.Ignore

class CalcTest {
    @Test
    fun `doubles two`() {}

    @Test fun halves() {}

    @Ignore @Test
    fun later() {}

    @org.junit.jupiter.api.Disabled("no")
    @org.junit.jupiter.api.Test
    fun qualified() {}

    @Nested
    inner class Negative {
        @Test
        fun down() {}
    }

    fun helper() {}
}

object NotAClass {
    @Test fun inObject() {}
}
"#;

    #[test]
    fn kotlin_tests_are_annotated_functions_names_without_backticks() {
        assert!(testcalls::reads(Language::Kotlin));
        let calls = calls(Language::Kotlin, KOTLIN);
        let rows = |d: usize, t: &str, g: bool, s: bool, at: &str| {
            (d, t.to_string(), g, s, at.to_string())
        };
        assert_eq!(
            shape(KOTLIN, &calls),
            vec![
                rows(0, "demo.sub.CalcTest", true, false, "CalcTest"),
                rows(1, "doubles two", false, false, "`doubles two`"),
                rows(1, "halves", false, false, "halves"),
                rows(1, "later", false, true, "later"),
                rows(1, "qualified", false, true, "qualified"),
                rows(1, "Negative", true, false, "Negative"),
                rows(2, "down", false, false, "down"),
            ]
        );
    }
}
