//! The Java and Kotlin pack's rung 0 (`docs/java.md`, "Rung 0: text"): the
//! grammars' colours on Fleet's keys, as Fleet 1.48 paints a `.java` and a
//! `.kt` file, a `build.gradle`, a `settings.gradle.kts` and a
//! `.properties` file with Smart Mode off; their symbols, folds, comments
//! and syntax errors; Java's inheritance; `complete-statement`'s forms.
//!
//! The colours are checked against the measurement itself: beside each
//! file of `tests/data/jvm` stands what Fleet painted, one run of one
//! colour a line (`<name>.fleet.tsv`: the file's line from 1, the column,
//! the colour, the text), read off the probe's shots by the script
//! `docs/fleet-probe.md` names ("Java and Kotlin: the colours of a file").

use weep_syntax::relations::{super_via, Role, SuperVia};
use weep_syntax::symbols::outline;
use weep_syntax::{complete_statement, Highlighter, Language, SymbolKind, SyntaxTree};

const JAVA: &str = include_str!("data/jvm/Shapes.java");
const KOTLIN: &str = include_str!("data/jvm/Shapes.kt");
const GRADLE: &str = include_str!("data/jvm/build.gradle");
const KTS: &str = include_str!("data/jvm/settings.gradle.kts");
const PROPERTIES: &str = include_str!("data/jvm/application.properties");

/// The spans a whole text is painted with, checked to be the ones a parsed
/// tree gives.
fn placed(language: Language, source: &str) -> Vec<(usize, usize, &'static str)> {
    let tree = SyntaxTree::parse(language, source).expect("the grammar loads");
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

/// The keys whose colour in Fleet's dark theme is `colour` (several keys
/// share one: a keyword's is an escape's, a number's a call's).
fn keys_of(colour: &str) -> &'static [Option<&'static str>] {
    match colour {
        "#E0E1E4" => &[None],
        "#82D2CE" => &[Some("keyword"), Some("string.escape")],
        "#87C3FF" => &[Some("identifier.type")],
        "#ADD1DE" => &[Some("identifier.typeParameter")],
        "#FFFFFF" => &[Some("identifier.function.declaration")],
        "#EBC88D" => &[Some("number"), Some("identifier.function.call")],
        "#AF9CFF" => &[Some("identifier.field"), Some("identifier.field.static")],
        "#A8CC7C" => &[Some("metadata")],
        // One glyph's edge read a shade off.
        "#E394DC" | "#E293DB" => &[Some("string")],
        "#8F97A0" => &[Some("comment")],
        "#909191" => &[Some("comment.doc")],
        // Fleet's `comment.todo`, which WEEP's highlighter does not paint.
        "#81DE8A" => &[Some("comment")],
        other => panic!("a colour the table has no key for: {other}"),
    }
}

/// Where WEEP paints another colour than Fleet did, on purpose or because
/// a query takes whole nodes: (line, text of Fleet's run), each with its
/// reason where the list is given.
type Differs = [(usize, &'static str)];

/// Every run Fleet painted, against what WEEP paints there.
fn check(language: Language, source: &str, measured: &str, differs: &Differs) {
    let spans = placed(language, source);
    let starts: Vec<usize> = std::iter::once(0)
        .chain(source.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let mut seen = 0;
    let mut wrong = Vec::new();
    for row in measured.lines() {
        let mut cells = row.splitn(4, '\t');
        let line: usize = cells.next().unwrap().parse().unwrap();
        let column: usize = cells.next().unwrap().parse().unwrap();
        let colour = cells.next().unwrap();
        let text = cells.next().unwrap();
        let at = starts[line - 1] + column;
        assert_eq!(&source[at..at + text.len()], text, "line {line}");
        if differs.iter().any(|(l, t)| *l == line && *t == text) {
            seen += 1;
            continue;
        }
        let keys = keys_of(colour);
        for byte in at..at + text.len() {
            let key = key_at(&spans, byte);
            if !keys.contains(&key) {
                wrong.push(format!(
                    "line {line}, {text:?} (byte {}): Fleet {colour}, WEEP {key:?}",
                    byte - at
                ));
                break;
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(seen >= differs.len(), "a difference the file does not hold");
}

#[test]
fn java_is_painted_as_fleet_paints_it() {
    check(
        Language::Java,
        JAVA,
        include_str!("data/jvm/java.fleet.tsv"),
        &[
            // A doc comment's tag and its `<T>`: one node with the comment.
            (10, "@param"),
            (10, "<T>"),
        ],
    );
}

#[test]
fn kotlin_is_painted_as_fleet_paints_it() {
    check(
        Language::Kotlin,
        KOTLIN,
        include_str!("data/jvm/kotlin.fleet.tsv"),
        &[
            // A doc comment's tag and its name: one node with the comment.
            (9, "@param"),
            (9, "T"),
            // A short template: the grammar reads `$big` as the string's
            // text.
            (55, "$"),
            (55, "big"),
            // Fleet leaves these two words the text's colour: WEEP paints
            // them as the other words, on purpose.
            (73, "catch"),
            (75, "finally"),
            // A label's `@` (Fleet: `metadata`): one node with its name,
            // and one token with `continue` and with `this`.
            (78, "@"),
            (78, "@"),
            (80, "@"),
        ],
    );
}

#[test]
fn a_gradle_script_is_painted_as_fleet_paints_it() {
    check(
        Language::Groovy,
        GRADLE,
        include_str!("data/jvm/groovy.fleet.tsv"),
        &[
            // `testImplementation platform("…")`: the grammar reads the
            // command's argument as a name and the parentheses as the next
            // statement, so `platform` is no call.
            (16, "platform"),
            // Fleet left this one number the text's colour.
            (19, "10"),
        ],
    );
    check(
        Language::Kotlin,
        KTS,
        include_str!("data/jvm/kts.fleet.tsv"),
        // A script's top-level `val`: Fleet the text's colour, WEEP a
        // property's, as in a `.kt` file (one grammar, one query).
        &[(4, "limit")],
    );
}

#[test]
fn a_properties_file_is_painted_as_fleet_paints_it() {
    check(
        Language::Properties,
        PROPERTIES,
        include_str!("data/jvm/properties.fleet.tsv"),
        &[
            // Fleet's highlighting knows neither a `!` comment, nor a key
            // before `:`, nor an escaped space in a key: WEEP paints the
            // format.
            (2, "!"),
            (2, "another"),
            (2, "comment"),
            (5, "app.path:"),
            (9, "escaped\\"),
        ],
    );
}

/// A file's symbols, a row each: the depth as indentation, the kind, the
/// signature and the container.
fn listed(language: Language, source: &str) -> String {
    let tree = SyntaxTree::parse(language, source).unwrap();
    let mut out = String::new();
    for s in tree.symbols(source) {
        assert_eq!(&source[s.range.clone()], s.name);
        let within = s.container.map(|c| format!(" in {c}")).unwrap_or_default();
        out.push_str(&format!(
            "{}{:?} {}{within}\n",
            "  ".repeat(s.depth),
            s.kind,
            s.signature
        ));
    }
    out
}

#[test]
fn javas_types_and_members_are_symbols() {
    assert_eq!(listed(Language::Java, JAVA), "Trait Shape<T extends Number>\n  Method area(): double in Shape\n  Method label(): String in Shape\nTrait Namer\n  Method name(int index): String in Namer\nEnum Color\n  Variant RED in Color\n  Variant GREEN in Color\n  Variant BLUE in Color\nStruct Point(int x, int y)\nClass Square\n  Constant LIMIT: int in Square\n  Field count: int in Square\n  Field side: double in Square\n  Field tags: List<String> in Square\n  Method Square(double side) in Square\n  Method area(): double in Square\n  Method first(T[] items): T in Square\n  Method main(String[] args): void in Square\n");
    // The Symbols tool lays the same rows as a tree.
    let tree = SyntaxTree::parse(Language::Java, JAVA).unwrap();
    let rows = outline(&tree.symbols(JAVA));
    assert!(rows
        .iter()
        .any(|r| r.signature == "area(): double" && r.kind == SymbolKind::Method));
}

#[test]
fn kotlins_types_and_members_are_symbols() {
    assert_eq!(listed(Language::Kotlin, KOTLIN), "Trait Shape<T : Number>\n  Method area(): Double in Shape\n  Field label: String in Shape\nType Namer\nEnum Color\n  Variant RED in Color\n  Variant GREEN in Color\n  Variant BLUE in Color\nClass Point\n  Field x: Int in Point\n  Field y: Int in Point\nClass Result\nClass Empty\nConstant LIMIT\nClass Square\n  Field side: Double in Square\n  Field tags: MutableList<String> in Square\n  Field name: String in Square\n  Field count in Square\n  Method first(items: Array<T>): T? in Square\n  Method area(): Double in Square\nFunction twice(): Double\nFunction wait(ms: Long)\nFunction main(args: Array<String>)\n");
    assert_eq!(
        listed(Language::Properties, PROPERTIES),
        "Key server.port\nKey app.name\nKey app.path\nKey app.long\nKey empty\nKey escaped\\ key\n"
    );
    assert_eq!(listed(Language::Groovy, GRADLE), "");
}

#[test]
fn the_files_parse_and_their_syntax_errors_are_no_problems() {
    for (language, text) in [
        (Language::Java, JAVA),
        (Language::Kotlin, KOTLIN),
        (Language::Kotlin, KTS),
        (Language::Groovy, GRADLE),
        (Language::Properties, PROPERTIES),
    ] {
        let tree = SyntaxTree::parse(language, text).unwrap();
        assert!(!tree.tree().root_node().has_error(), "{language:?}");
        assert!(tree.problems().is_empty(), "{language:?}");
    }
    for language in [
        Language::Java,
        Language::Kotlin,
        Language::Groovy,
        Language::Properties,
    ] {
        assert!(!language.reports_syntax_errors(), "{language:?}");
    }
    // Java 25's module import is an error in the tree and no problem.
    let newer = "import module java.base;\n\nclass A {}\n";
    let tree = SyntaxTree::parse(Language::Java, newer).unwrap();
    assert!(tree.tree().root_node().has_error());
    assert!(tree.problems().is_empty());
    // A compact source file's method is a function.
    assert_eq!(
        listed(Language::Java, "void main() {\n}\n"),
        "Function main(): void\n"
    );
    // The rows the grammars are named after, with Fleet's names.
    for (path, language, name) in [
        ("src/A.java", Language::Java, "Java"),
        ("src/A.kt", Language::Kotlin, "Kotlin"),
        ("build.gradle", Language::Groovy, "Groovy"),
        ("Jenkinsfile", Language::Groovy, "Groovy"),
        ("gradle.properties", Language::Properties, "Properties"),
    ] {
        let found = Language::from_path(std::path::Path::new(path));
        assert_eq!(found, Some(language), "{path}");
        assert_eq!(language.display_name(), name);
    }
    // A Kotlin script is Kotlin's grammar on a row of its own.
    let script = std::path::Path::new("build.gradle.kts");
    assert_eq!(Language::from_path(script), Some(Language::Kotlin));
    assert_eq!(weep_lang::of_path(script).unwrap().name, "Kotlin Script");
    assert_eq!(Language::Java.line_comment(), Some("// "));
    assert_eq!(Language::Properties.line_comment(), Some("# "));
    assert_eq!(Language::Properties.block_comment(), None);
}

#[test]
fn blocks_comments_and_brackets_fold() {
    for (language, source, folds) in [
        // The doc comment, the types' and the methods' bodies, the loop's,
        // the `switch`'s, the `try`'s three blocks.
        (
            Language::Java,
            JAVA,
            "[(7, 10), (11, 17), (14, 16), (20, 22), (28, 77), (34, 37), (40, 42), (45, 47), (49, 76), (60, 63), (64, 67), (68, 71), (71, 73), (73, 75)]",
        ),
        (Language::Kotlin, KOTLIN, "[(6, 9), (10, 13), (27, 43), (31, 34), (36, 38), (40, 42), (49, 80), (60, 63), (64, 67), (68, 72), (72, 74), (74, 76)]"),
        (Language::Groovy, GRADLE, "[(1, 4), (9, 11), (13, 16), (21, 26), (22, 25), (28, 30)]"),
    ] {
        let tree = SyntaxTree::parse(language, source).unwrap();
        let rows: Vec<(usize, usize)> = tree
            .folds(source)
            .iter()
            .map(|f| (f.start_row, f.end_row))
            .collect();
        assert_eq!(format!("{rows:?}"), folds, "{language:?}");
    }
    let open = JAVA.find("{\n        return \"shape\"").unwrap();
    let tree = SyntaxTree::parse(Language::Java, JAVA).unwrap();
    assert!(tree.matching_bracket(open).is_some());
}

#[test]
fn javas_types_and_methods_mark_their_relations() {
    assert_eq!(super_via(Language::Java), Some(SuperVia::Supertypes));
    assert_eq!(super_via(Language::Kotlin), None);
    let tree = SyntaxTree::parse(Language::Java, JAVA).unwrap();
    let seen: Vec<String> = tree
        .declarations(JAVA)
        .into_iter()
        .map(|d| {
            assert_eq!(&JAVA[d.name_range.clone()], d.name);
            let within = d.container.map(|c| &JAVA[c]).unwrap_or("-");
            format!("{:?} {} {within} {}", d.role, d.name, d.concrete)
        })
        .collect();
    assert_eq!(seen.join("\n"), "Type Shape - false\nMember area Shape false\nMember label Shape true\nType Namer - false\nMember name Namer false\nType Color - false\nType Point - false\nType Square - false\nInheriting area Square true");
    let shape = JAVA.find("interface Shape").unwrap();
    let member = tree.member_named(JAVA, shape, "area").unwrap();
    assert_eq!(member.role, Role::Member);
    // A class between two others: its method overrides and may be
    // overridden, unless it or its class is final; a class that names no
    // supertype has members alone.
    let middle = "abstract class Base implements Shape {\n    public String describe() { return \"\"; }\n    public final int sides() { return 0; }\n    static int count() { return 0; }\n}\nfinal class Leaf extends Base {\n    public String describe() { return \"leaf\"; }\n}\nclass Alone {\n    void run() {}\n}\n";
    let tree = SyntaxTree::parse(Language::Java, middle).unwrap();
    let seen: Vec<String> = tree
        .declarations(middle)
        .into_iter()
        .map(|d| format!("{:?} {}", d.role, d.name))
        .collect();
    assert_eq!(
        seen,
        [
            "Type Base",
            "Member describe",
            "Inheriting describe",
            "Inheriting sides",
            "Type Leaf",
            "Inheriting describe",
            "Type Alone",
            "Member run",
        ]
    );
}

fn complete(language: Language, unit: &str, text: &str) -> String {
    let caret = text.find('|').expect("a caret");
    let text = text.replacen('|', "", 1);
    let tree = SyntaxTree::parse(language, &text);
    let edit = complete_statement(language, &text, tree.as_ref(), caret, unit).expect("an edit");
    let mut out = text.clone();
    let inserted = format!("{}|{}", &edit.text[..edit.caret], &edit.text[edit.caret..]);
    out.replace_range(edit.range, &inserted);
    out
}

#[test]
fn complete_statement_in_javas_form() {
    for (before, after) in [
        // A statement takes its `;`.
        (
            "class A {\n    void f() {\n        int x = g(1|\n    }\n}\n",
            "class A {\n    void f() {\n        int x = g(1);|\n    }\n}\n",
        ),
        // A head takes its body.
        (
            "class A {\n    void f() {\n        if (x > 0|\n    }\n}\n",
            "class A {\n    void f() {\n        if (x > 0) {\n            |\n        }\n    }\n}\n",
        ),
        // A method's head among a class's members; a field its `;`.
        (
            "class A {\n    public int size(|\n}\n",
            "class A {\n    public int size() {\n        |\n    }\n}\n",
        ),
        (
            "class A {\n    private int size = 3|\n}\n",
            "class A {\n    private int size = 3;|\n}\n",
        ),
        // An interface's method has no body, a default one has.
        (
            "interface A {\n    int size(|\n}\n",
            "interface A {\n    int size();|\n}\n",
        ),
        (
            "interface A {\n    default int size(|\n}\n",
            "interface A {\n    default int size() {\n        |\n    }\n}\n",
        ),
        // A type's head.
        ("public class A|", "public class A {\n    |\n}"),
        (
            "record P(int x, int y|",
            "record P(int x, int y) {\n    |\n}",
        ),
        // An argument on a line of its own takes its `,`.
        (
            "class A {\n    void f() {\n        g(\n            1|\n        );\n    }\n}\n",
            "class A {\n    void f() {\n        g(\n            1,|\n        );\n    }\n}\n",
        ),
    ] {
        assert_eq!(complete(Language::Java, "    ", before), after, "{before}");
    }
    // An annotation's line ends nothing: a line opens below it.
    let annotated = complete(Language::Java, "    ", "class A {\n    @Override|\n}\n");
    assert!(!annotated.contains(';'), "{annotated}");
}

#[test]
fn complete_statement_in_kotlins_form() {
    for (before, after) in [
        // A head takes its body; nothing ends a statement.
        ("fun f(|", "fun f() {\n    |\n}"),
        (
            "fun f() {\n    if (x > 0|\n}\n",
            "fun f() {\n    if (x > 0) {\n        |\n    }\n}\n",
        ),
        (
            "fun f() {\n    val x = g(1|\n}\n",
            "fun f() {\n    val x = g(1)|\n}\n",
        ),
    ] {
        assert_eq!(
            complete(Language::Kotlin, "    ", before),
            after,
            "{before}"
        );
    }
    // An expression body is no head; a class needs no body.
    let expression = complete(Language::Kotlin, "    ", "fun f() = g(1|");
    assert_eq!(expression, "fun f() = g(1)|");
    let class = complete(Language::Kotlin, "    ", "data class P(val x: Int|");
    assert_eq!(class, "data class P(val x: Int)|");
}
