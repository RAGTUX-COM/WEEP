//! The Python pack's rung 0 (`docs/roadmap.md`, "A language pack"): its
//! grammar's colours on Fleet's keys, its symbols, folds, brackets and
//! comments, the declarations of its classes, its tests and imports, and
//! `complete-statement`'s form for it.

use std::path::Path;
use weep_syntax::indent::{after_line, Step};
use weep_syntax::relations::{super_via, Role, SuperVia};
use weep_syntax::symbols::{crumb_at, declared, outline, searched};
use weep_syntax::testcalls::{reads, titles};
use weep_syntax::{
    complete_statement, enclosing_heads, Highlighter, Language, Shows, SymbolKind, SyntaxTree,
};

/// The file Fleet 1.48 was shown (`docs/fleet-probe.md`, "Python: the
/// colours of a file").
const SHAPES: &str = r#""""Shapes and their areas."""
import math
from dataclasses import dataclass
from typing import Optional

LIMIT = 10
count = 0


@dataclass
class Shape(Base, metaclass=Meta):
    """A shape."""
    width: int = 0

    def __init__(self, width: int, name: str = "s") -> None:
        self.width = width
        super().__init__()

    @property
    def area(self) -> float:
        return self.width * 2.5 + 0x1F

    @classmethod
    def make(cls, *args, **kwargs):
        return cls(len(args))


async def fetch(url, retries=3):
    global count
    data = await get(url)
    while True:
        if data is None and not retries or count > LIMIT:
            break
        elif retries:
            pass
        else:
            continue
    for i in range(10):
        print(f"item {i + 1}: {data!r}\n", b'\x00', r"raw\d")
    try:
        x = lambda y: y ** 2
    except ValueError as e:
        raise RuntimeError("bad") from e
    finally:
        del x
    with open(url) as f:
        yield f
    assert isinstance(f, str), 'msg'
    return [n for n in data if n in (1, 2)]


match command:
    case [x, *rest] if x > 0:
        type Alias = list[int]
    case _:
        pass

# TODO: more
if __name__ == "__main__":
    print(Shape(1).area, True, False, None, __file__, self)
"#;

/// `source`'s spans as their bytes and keys, the tree's checked against
/// the whole text's.
fn placed(source: &str) -> Vec<(usize, usize, &'static str)> {
    let tree = SyntaxTree::parse(Language::Python, source).unwrap();
    let mut highlighter = Highlighter::new();
    let whole = highlighter.highlight(Language::Python, source.as_bytes());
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

/// The key painted at byte `at`; None when nothing paints it, or only
/// keys whose colour is the text's in Fleet's themes (a name, a
/// punctuation mark: what Fleet leaves unpainted).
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

/// Every token of the probe's file with the key Fleet's colour is (the
/// probe's table; `None` the text's colour), in the order they stand.
#[test]
fn shapes_is_painted_as_fleet_paints_it() {
    let spans = placed(SHAPES);
    let rows: &[(&str, &str, usize, Option<&str>)] = &[
        // (after, token, nth occurrence after it, key)
        ("\"\"\"Shapes", "\"\"\"Shapes", 0, Some("comment.doc")),
        ("import math", "import", 0, Some("keyword")),
        ("import math", "math", 0, None),
        ("from dataclasses", "from", 0, Some("keyword")),
        ("from dataclasses", "dataclasses", 0, None),
        ("import dataclass", "dataclass", 0, None),
        ("Optional", "Optional", 0, None),
        ("LIMIT = 10", "LIMIT", 0, None),
        ("LIMIT = 10", "10", 0, Some("number")),
        ("count = 0", "count", 0, None),
        ("@dataclass", "@", 0, None),
        ("@dataclass", "dataclass", 0, Some("metadata")),
        ("class Shape", "class", 0, Some("keyword")),
        ("class Shape", "Shape", 0, Some("identifier.type")),
        ("class Shape", "Base", 0, None),
        ("class Shape", "metaclass", 0, None),
        ("class Shape", "Meta", 0, None),
        ("\"\"\"A shape", "\"\"\"A shape", 0, Some("comment.doc")),
        ("width: int", "width", 0, None),
        ("width: int", "int", 0, Some("identifier.type")),
        ("def __init__", "def", 0, Some("keyword")),
        (
            "def __init__",
            "__init__",
            0,
            Some("identifier.function.declaration"),
        ),
        // A parameter is `identifier.parameter`, the text's colour.
        ("def __init__", "self", 0, Some("identifier.parameter")),
        ("def __init__", "name", 0, Some("identifier.parameter")),
        ("def __init__", "str", 0, Some("identifier.type")),
        ("def __init__", "\"s\"", 0, Some("string")),
        ("def __init__", "->", 0, None),
        ("def __init__", "None", 0, Some("keyword")),
        ("self.width = width", "self", 0, None),
        ("self.width = width", "width", 0, None),
        ("super()", "super", 0, Some("identifier.function.call")),
        ("super()", "__init__", 0, Some("identifier.function.call")),
        ("@property", "@", 0, None),
        ("@property", "property", 0, Some("metadata")),
        (
            "def area",
            "area",
            0,
            Some("identifier.function.declaration"),
        ),
        ("def area", "float", 0, Some("identifier.type")),
        ("return self", "return", 0, Some("keyword")),
        ("return self", "*", 0, None),
        ("return self", "2.5", 0, Some("number")),
        ("return self", "0x1F", 0, Some("number")),
        ("@classmethod", "classmethod", 0, Some("metadata")),
        ("def make", "cls", 0, Some("identifier.parameter")),
        ("def make", "args", 0, Some("identifier.parameter")),
        ("def make", "kwargs", 0, Some("identifier.parameter")),
        ("return cls", "cls", 0, Some("identifier.function.call")),
        ("return cls", "len", 0, Some("identifier.function.call")),
        ("async def", "async", 0, Some("keyword")),
        (
            "async def",
            "fetch",
            0,
            Some("identifier.function.declaration"),
        ),
        ("async def", "url", 0, Some("identifier.parameter")),
        ("async def", "retries", 0, Some("identifier.parameter")),
        ("global count", "global", 0, Some("keyword")),
        ("global count", "count", 0, None),
        ("await get", "await", 0, Some("keyword")),
        ("await get", "get", 0, Some("identifier.function.call")),
        ("while True", "while", 0, Some("keyword")),
        ("while True", "True", 0, Some("keyword")),
        ("if data is None", "if", 0, Some("keyword")),
        ("if data is None", "is", 0, Some("keyword")),
        ("if data is None", "None", 0, Some("keyword")),
        ("if data is None", "and", 0, Some("keyword")),
        ("if data is None", "not", 0, Some("keyword")),
        ("retries or", "or", 0, Some("keyword")),
        ("if data is None", ">", 0, None),
        ("if data is None", "LIMIT", 0, None),
        ("break", "break", 0, Some("keyword")),
        ("elif", "elif", 0, Some("keyword")),
        ("pass", "pass", 0, Some("keyword")),
        ("else:", "else", 0, Some("keyword")),
        ("continue", "continue", 0, Some("keyword")),
        ("for i in", "for", 0, Some("keyword")),
        ("for i in", "in", 0, Some("keyword")),
        ("for i in", "range", 0, Some("identifier.function.call")),
        ("print(f", "print", 0, Some("identifier.function.call")),
        // The f-string: its text and `!r` and `\n` the string's, its
        // braces format items, what they hold code.
        ("print(f", "f\"", 0, Some("string")),
        ("print(f", "item", 0, Some("string")),
        ("print(f", "{", 0, Some("string.formatItem")),
        ("print(f", "i + 1", 0, None),
        ("print(f", "+", 0, None),
        ("print(f", "1}", 0, Some("number")),
        ("print(f", "}", 0, Some("string.formatItem")),
        ("print(f", "data", 0, None),
        ("print(f", "!r", 0, Some("string")),
        ("print(f", "\\n", 0, Some("string")),
        // A bytes literal is painted apart, its escape an escape's.
        ("b'", "b'", 0, Some("metadata")),
        ("b'", "\\x00", 0, Some("string.escape")),
        ("r\"raw", "r\"raw\\d\"", 0, Some("string")),
        ("r\"raw", "\\d", 0, Some("string")),
        ("try:", "try", 0, Some("keyword")),
        ("lambda", "lambda", 0, Some("keyword")),
        ("lambda", "y", 0, Some("identifier.parameter")),
        ("lambda", "**", 0, None),
        ("except", "except", 0, Some("keyword")),
        ("except", "ValueError", 0, None),
        ("except", "as", 0, Some("keyword")),
        ("except", "e:", 0, None),
        ("raise", "raise", 0, Some("keyword")),
        ("raise", "RuntimeError", 0, Some("identifier.function.call")),
        ("raise", "\"bad\"", 0, Some("string")),
        ("raise", "from", 0, Some("keyword")),
        ("finally", "finally", 0, Some("keyword")),
        ("del x", "del", 0, Some("keyword")),
        ("with open", "with", 0, Some("keyword")),
        ("with open", "open", 0, Some("identifier.function.call")),
        ("yield", "yield", 0, Some("keyword")),
        ("assert", "assert", 0, Some("keyword")),
        ("assert", "isinstance", 0, Some("identifier.function.call")),
        ("assert", "str", 0, None),
        ("assert", "'msg'", 0, Some("string")),
        ("[n for", "n", 0, None),
        ("match command", "match", 0, Some("keyword")),
        ("match command", "command", 0, None),
        ("case [x", "case", 0, Some("keyword")),
        // The soft keyword `type` and the alias's names: plain text.
        ("type Alias", "type", 0, None),
        ("type Alias", "Alias", 0, None),
        ("type Alias", "list", 0, None),
        ("type Alias", "int", 0, None),
        ("case _", "_", 0, None),
        ("# TODO", "# TODO: more", 0, Some("comment")),
        ("if __name__", "__name__", 0, None),
        ("if __name__", "==", 0, None),
        ("if __name__", "\"__main__\"", 0, Some("string")),
        ("Shape(1)", "Shape", 0, Some("identifier.function.call")),
        ("Shape(1)", "area", 0, None),
        ("Shape(1)", "False", 0, Some("keyword")),
        ("Shape(1)", "__file__", 0, None),
        ("Shape(1)", "self", 0, None),
        ("Shape(1)", "(", 0, None),
        ("Shape(1)", ",", 0, None),
    ];
    for &(after, token, nth, key) in rows {
        let at = find(SHAPES, after, token, nth);
        assert_eq!(key_at(&spans, at), key, "{token:?} after {after:?}");
    }
}

/// What the probe's file did not show, painted by analogy (estimates,
/// `docs/fleet-probe.md`): an annotation's generic types, a decorator's
/// dotted name and its arguments, a function's docstring, escapes in a
/// plain string, the other parameters' forms, `nonlocal`.
#[test]
fn the_rest_is_painted_by_analogy() {
    let source = r#"@pytest.mark.parametrize("n", [1, 2])
def check(n: Optional[list[int]], *rest: str, key=None, **opts) -> dict[str, int]:
    """Doc with \t an escape."""
    nonlocal total
    s = "tab\there"
    return {k: v for k, v in opts.items()}
"#;
    let spans = placed(source);
    for (after, token, key) in [
        ("@pytest", "pytest", Some("metadata")),
        ("@pytest", "mark", Some("metadata")),
        ("@pytest", ".", Some("metadata")),
        ("@pytest", "parametrize", Some("metadata")),
        ("@pytest", "\"n\"", Some("string")),
        ("@pytest", "1", Some("number")),
        (
            "def check",
            "check",
            Some("identifier.function.declaration"),
        ),
        ("def check", "Optional", Some("identifier.type")),
        ("def check", "list", Some("identifier.type")),
        ("def check", "int", Some("identifier.type")),
        ("def check", "rest", Some("identifier.parameter")),
        ("def check", "key", Some("identifier.parameter")),
        ("def check", "opts", Some("identifier.parameter")),
        ("-> dict", "dict", Some("identifier.type")),
        ("\"\"\"Doc", "\"\"\"Doc", Some("comment.doc")),
        ("\"\"\"Doc", "\\t", Some("comment.doc")),
        ("nonlocal", "nonlocal", Some("keyword")),
        ("s = ", "\\t", Some("string.escape")),
        ("opts.items", "items", Some("identifier.function.call")),
    ] {
        let at = find(source, after, token, 0);
        assert_eq!(key_at(&spans, at), key, "{token:?} after {after:?}");
    }
}

#[test]
fn a_python_file_is_python() {
    for path in ["a.py", "stubs/a.pyi", "gui.pyw"] {
        assert_eq!(Language::from_path(Path::new(path)), Some(Language::Python));
    }
    assert_eq!(Language::Python.display_name(), "Python");
    assert_eq!(Language::Python.line_comment(), Some("# "));
    assert!(Language::Python.reports_syntax_errors());
    // A Markdown fence or a `lang` names it so.
    assert_eq!(Language::from_injection("python"), Some(Language::Python));
    assert_eq!(Language::from_injection("py"), Some(Language::Python));
    assert!(Highlighter::new().supports(Language::Python));
}

/// The symbols of real-looking code, as each reader has them.
#[test]
fn classes_functions_methods_and_names_are_symbols() {
    let source = r#""""Inventory."""
from __future__ import annotations

__all__ = ["Item", "load"]
__version__ = "1.0"
MAX_ITEMS = 100
_CACHE: dict[str, int] = {}
first, second = 1, 2
left = right = 0
first = 3

try:
    import ujson as json
except ImportError:
    json = None

type Pair = tuple[int, int]


class Item(Base):
    """An item."""

    DEFAULT_NAME = "item"
    name: str
    price: float = 0.0

    def __init__(self, name: str, price: float = 0.0) -> None:
        self.name = name

    @property
    def total(self) -> float:
        return self.price

    @total.setter
    def total(self, value: float) -> None:
        self.price = value

    @staticmethod
    async def fetch(url):
        def parse(data):
            return data

        class Reply:
            pass

        return parse(url)

    class Meta:
        ordering = ["name"]


def load(path,
         *, strict=False):
    local = 1
    return local


if __name__ == "__main__":
    args = parse_args()
"#;
    let tree = SyntaxTree::parse(Language::Python, source).unwrap();
    assert!(tree.problems().is_empty(), "{:?}", tree.problems());
    let symbols = tree.symbols(source);
    let row = |signature: &str, kind, depth| (signature.to_string(), kind, depth);
    let got: Vec<_> = symbols
        .iter()
        .map(|s| (s.signature.clone(), s.kind, s.depth))
        .collect();
    use SymbolKind::*;
    assert_eq!(
        got,
        [
            row("__version__", Variable, 0),
            row("MAX_ITEMS", Constant, 0),
            row("_CACHE: dict[str, int]", Constant, 0),
            row("first", Variable, 0),
            row("second", Variable, 0),
            row("left", Variable, 0),
            row("right", Variable, 0),
            row("json", Variable, 0),
            row("Pair", Type, 0),
            row("Item", Class, 0),
            row("DEFAULT_NAME", Constant, 1),
            row("name: str", Field, 1),
            row("price: float", Field, 1),
            row("__init__(self, name: str, price: float = 0.0)", Method, 1),
            row("total", Key, 1),
            row("total", Key, 1),
            row("fetch(url)", Method, 1),
            row("parse(data)", Function, 2),
            row("Reply", Class, 2),
            row("Meta", Class, 1),
            row("ordering", Field, 2),
            row("load(path, *, strict=False)", Function, 0),
            row("args", Variable, 0),
        ]
    );
    // The name is what Goto selects; a decorated definition's lines start
    // at its first decorator.
    let fetch = symbols.iter().find(|s| s.name == "fetch").unwrap();
    assert_eq!(&source[fetch.range.clone()], "fetch");
    assert_eq!(fetch.start, source.find("@staticmethod").unwrap());
    assert_eq!(fetch.container.as_deref(), Some("Item"));
    // A property's setter is in no list; what a function defines is
    // found, never declared.
    let setter = symbols.iter().filter(|s| s.name == "total").nth(1).unwrap();
    assert_eq!(setter.shows, Shows::NONE);
    let parse = symbols.iter().find(|s| s.name == "parse").unwrap();
    assert_eq!(parse.shows, Shows::FOUND);
    let names = |view: Vec<weep_syntax::Symbol>| -> Vec<String> {
        view.into_iter().map(|s| s.name).collect()
    };
    assert_eq!(
        names(outline(&symbols))
            .iter()
            .filter(|n| *n == "total")
            .count(),
        1
    );
    assert!(names(searched(&symbols)).contains(&"parse".to_string()));
    assert!(!names(declared(&symbols)).contains(&"parse".to_string()));
    assert!(names(declared(&symbols)).contains(&"fetch".to_string()));
    // The crumb: the innermost definition around the caret.
    let crumb = |needle: &str| crumb_at(&symbols, source.find(needle).unwrap());
    assert_eq!(crumb("return data").as_deref(), Some("parse"));
    assert_eq!(crumb("self.name = name").as_deref(), Some("__init__"));
    assert_eq!(crumb("self.price = value").as_deref(), Some("total"));
    assert_eq!(crumb("local = 1").as_deref(), Some("load"));
    // Every badge: a class `C`, a method `m`, a function `f`, a property
    // `p`, a field `f`, a constant `C`, a variable `v`, an alias `T`.
    let letter = |kind: SymbolKind| kind.badge().letter;
    assert_eq!(
        [Class, Method, Function, Key, Field, Constant, Variable, Type].map(letter),
        [
            Some("C"),
            Some("m"),
            Some("f"),
            Some("p"),
            Some("f"),
            Some("C"),
            Some("v"),
            Some("T")
        ]
    );
}

#[test]
fn blocks_strings_and_brackets_fold() {
    let source = "class A:\n    \"\"\"Doc\n    more.\"\"\"\n\n    def f(self,\n          x):  # note\n        if x:\n            return [\n                1,\n            ]\n        return None\n\n\nx = 1\n";
    let tree = SyntaxTree::parse(Language::Python, source).unwrap();
    let folds = tree.folds(source);
    let rows: Vec<(usize, usize)> = folds.iter().map(|f| (f.start_row, f.end_row)).collect();
    assert_eq!(
        rows,
        [
            // The class's body, from its `:`.
            (0, 10),
            // The docstring, between its quotes.
            (1, 2),
            // The parameters, then the body from the `:` after them.
            (4, 5),
            (5, 10),
            (6, 9),
            (7, 9),
        ]
    );
    let class = &folds[0];
    assert_eq!(&source[class.inner.clone()][..5], "\n    ");
    assert!(source[class.inner.clone()].ends_with("return None"));
    let docstring = &folds[1];
    assert_eq!(&source[docstring.inner.clone()], "Doc\n    more.");
    // A comment after the head's `:` stands in the fold.
    let body = &folds[3];
    assert!(source[body.inner.clone()].starts_with("  # note"));
    // The sticky heads over a line deep inside.
    assert_eq!(enclosing_heads(&folds, 8), [0, 5, 6, 7]);
    // A bracket matches its pair; a bracket in a string none.
    let open = source.find("[\n").unwrap();
    let close = source.find("]\n").unwrap();
    assert_eq!(tree.matching_bracket(open), Some((open, close)));
    let source = "s = '(' + f\"{a[0]}\"  # (\n";
    let tree = SyntaxTree::parse(Language::Python, source).unwrap();
    assert_eq!(tree.matching_bracket(source.find('(').unwrap()), None);
    let brace = source.find('{').unwrap();
    assert_eq!(
        tree.matching_bracket(brace),
        Some((brace, source.find('}').unwrap()))
    );
}

#[test]
fn comments_strings_errors_and_selections() {
    let source = "# TODO: one\nx = '# no'  # FIXME two\ndef f():\n    \"\"\"Doc # no.\"\"\"\n    return f\"{x}\" 'b'\n";
    let tree = SyntaxTree::parse(Language::Python, source).unwrap();
    let texts = |ranges: Vec<std::ops::Range<usize>>| -> Vec<&str> {
        ranges.into_iter().map(|r| &source[r]).collect()
    };
    assert_eq!(texts(tree.comments(source)), ["# TODO: one", "# FIXME two"]);
    assert_eq!(
        texts(tree.strings()),
        ["'# no'", "\"\"\"Doc # no.\"\"\"", "f\"{x}\" 'b'"]
    );
    assert!(tree.problems().is_empty());
    // A syntax error is a problem.
    let broken = "def f(:\n    pass\n";
    let tree = SyntaxTree::parse(Language::Python, broken).unwrap();
    assert!(!tree.problems().is_empty());
    // Selections grow from a name to its call, the statement, the block.
    let source = "def f():\n    if x:\n        g(a, b)\n";
    let tree = SyntaxTree::parse(Language::Python, source).unwrap();
    let a = source.find("a,").unwrap();
    let mut range = tree.expand(a..a).unwrap();
    let mut seen = vec![&source[range.clone()]];
    while let Some(next) = tree.expand(range.clone()) {
        range = next;
        seen.push(&source[range.clone()]);
    }
    assert_eq!(
        seen,
        [
            "a",
            "(a, b)",
            "g(a, b)",
            "if x:\n        g(a, b)",
            "def f():\n    if x:\n        g(a, b)",
            source,
        ]
    );
    let call = source.find("g(a").unwrap();
    assert_eq!(
        tree.shrink(call..call + "g(a, b)".len(), a),
        Some(a - 1..a + "(a, b)".len() - 1)
    );
}

/// The classes and their members that take part in inheritance.
#[test]
fn classes_with_bases_mark_their_members() {
    let source = r#"class Base:
    kind = "base"

    def area(self):
        return 0

    def __secret(self):
        pass

    @property
    def name(self):
        return ""

    @name.setter
    def name(self, value):
        pass


@final
class Square(Base, metaclass=Meta):
    def area(self):
        return 1

    def __init__(self):
        super().__init__()


class Alone(metaclass=Meta):
    def run(self):
        class Inner(Square):
            def area(self):
                return 2
"#;
    let tree = SyntaxTree::parse(Language::Python, source).unwrap();
    let seen: Vec<(Role, String)> = tree
        .declarations(source)
        .into_iter()
        .map(|d| {
            assert_eq!(&source[d.name_range.clone()], d.name);
            assert!(d.concrete);
            (d.role, d.name)
        })
        .collect();
    let s = |role, name: &str| (role, name.to_string());
    assert_eq!(
        seen,
        [
            s(Role::Type, "Base"),
            s(Role::Member, "kind"),
            s(Role::Member, "area"),
            s(Role::Member, "name"),
            s(Role::Type, "Square"),
            s(Role::Member, "area"),
            s(Role::Inheriting, "area"),
            s(Role::Member, "__init__"),
            s(Role::Inheriting, "__init__"),
            s(Role::Type, "Alone"),
            s(Role::Member, "run"),
            s(Role::Type, "Inner"),
            s(Role::Member, "area"),
            s(Role::Inheriting, "area"),
        ]
    );
    assert_eq!(super_via(Language::Python), Some(SuperVia::Supertypes));
    // A decorated class's lines start at its decorator; a member is found
    // by name from anywhere in its class.
    let all = tree.declarations(source);
    let square = all.iter().find(|d| d.name == "Square").unwrap();
    assert_eq!(square.range.start, source.find("@final").unwrap());
    let found = tree
        .member_named(source, source.find("class Base").unwrap(), "area")
        .unwrap();
    assert_eq!(found.name_range.start, source.find("area").unwrap());
}

const TESTS: &str = r#"import os
import pytest, unittest.mock as mock
from . import helpers
from ..pkg.util import thing
from unittest import TestCase, IsolatedAsyncioTestCase


def test_adds():
    assert 1 + 1 == 2


async def test_fetches():
    pass


@pytest.mark.skip(reason="later")
def test_later():
    pass


@pytest.mark.parametrize("n", [1, 2])
def test_each(n):
    def test_inner():
        pass


@unittest.skipIf(os.name == "nt", "posix")
def testing_prefix():
    pass


def helper_test():
    pass


class TestMath:
    def test_one(self):
        pass

    def helper(self):
        pass

    class TestNested:
        @pytest.mark.skip
        def test_two(self):
            pass


@unittest.skip("broken")
class CaseTests(unittest.TestCase):
    def test_three(self):
        pass

    async def test_four(self):
        pass


class Async(IsolatedAsyncioTestCase):
    async def test_five(self):
        pass


class NotATest:
    def test_six(self):
        pass


if '__main__' == __name__:
    import sys
    unittest.main()
"#;

#[test]
fn pytests_and_unittests_are_test_calls() {
    let tree = SyntaxTree::parse(Language::Python, TESTS).unwrap();
    assert!(reads(Language::Python));
    let calls = tree.test_calls(TESTS);
    let seen: Vec<String> = calls
        .iter()
        .enumerate()
        .map(|(i, call)| {
            let path: Vec<&str> = titles(&calls, i).into_iter().map(|(t, _)| t).collect();
            assert!(!call.only);
            assert_eq!(call.pattern, None);
            assert!(call.range.start <= call.name_range.start);
            let mut line = format!(
                "{} {}",
                if call.group { "group" } else { "test" },
                path.join(" > ")
            );
            if call.skipped {
                line.push_str(" skipped");
            }
            line
        })
        .collect();
    assert_eq!(
        seen,
        [
            "test test_adds",
            "test test_fetches",
            "test test_later skipped",
            "test test_each",
            "test testing_prefix",
            "group TestMath",
            "test TestMath > test_one",
            "group TestMath > TestNested",
            "test TestMath > TestNested > test_two skipped",
            "group CaseTests skipped",
            "test CaseTests > test_three",
            "test CaseTests > test_four",
            "group Async",
            "test Async > test_five",
            "test __main__",
        ]
    );
    // A test's icon stands on its name, a decorated one's lines start at
    // its decorator; the main guard's on its condition.
    let later = &calls[2];
    assert_eq!(&TESTS[later.name_range.clone()], "test_later");
    assert_eq!(later.range.start, TESTS.find("@pytest.mark.skip(").unwrap());
    let main = calls.last().unwrap();
    assert_eq!(&TESTS[main.name_range.clone()], "'__main__' == __name__");
    assert!(TESTS[main.range.clone()].starts_with("if '__main__'"));
    assert_eq!(main.parent, None);
    assert_eq!(
        tree.imports(TESTS),
        [
            "os",
            "pytest",
            "unittest.mock",
            ".",
            "..pkg.util",
            "unittest",
            "sys"
        ]
    );
}

#[test]
fn only_a_main_guard_is_one() {
    let guards = |source: &str| -> Vec<String> {
        let tree = SyntaxTree::parse(Language::Python, source).unwrap();
        tree.test_calls(source)
            .into_iter()
            .map(|c| source[c.name_range].to_string())
            .collect()
    };
    assert_eq!(
        guards("if __name__ == \"__main__\":\n    main()\n"),
        ["__name__ == \"__main__\""]
    );
    assert_eq!(
        guards("if __name__ == '__main__':  # run\n    main()\n"),
        ["__name__ == '__main__'"]
    );
    for source in [
        "if __name__ != \"__main__\":\n    pass\n",
        "if __name__ == \"main\":\n    pass\n",
        "if name == \"__main__\":\n    pass\n",
        "if __name__ == f\"__main__\":\n    pass\n",
        "if __name__ == \"__main__\" and x:\n    pass\n",
        "def f():\n    if __name__ == \"__main__\":\n        pass\n",
    ] {
        assert!(guards(source).is_empty(), "{source:?}");
    }
    // `from __future__` is a module too.
    let source = "from __future__ import annotations\n";
    let tree = SyntaxTree::parse(Language::Python, source).unwrap();
    assert_eq!(tree.imports(source), ["__future__"]);
}

/// `text` with `|` as the caret, completed; the result with `|` at the
/// new caret.
fn complete(text: &str) -> String {
    let caret = text.find('|').expect("a caret");
    let text = text.replacen('|', "", 1);
    let tree = SyntaxTree::parse(Language::Python, &text);
    let edit =
        complete_statement(Language::Python, &text, tree.as_ref(), caret, "    ").expect("an edit");
    let mut out = text.clone();
    let inserted = format!("{}|{}", &edit.text[..edit.caret], &edit.text[edit.caret..]);
    out.replace_range(edit.range, &inserted);
    out
}

#[test]
fn complete_statement_gives_heads_their_colon_and_closes_the_rest() {
    for (before, after) in [
        // A block head takes its `:` and an indented line.
        ("if x > 1|", "if x > 1:\n    |"),
        ("    elif x|", "    elif x:\n        |"),
        ("else|", "else:\n    |"),
        ("for i in ra|nge(3)", "for i in range(3):\n    |"),
        ("while True|", "while True:\n    |"),
        ("with open(p) as f|", "with open(p) as f:\n    |"),
        ("try|", "try:\n    |"),
        ("except ValueError as e|", "except ValueError as e:\n    |"),
        ("finally|", "finally:\n    |"),
        ("def f(a, b=1) -> int|", "def f(a, b=1) -> int:\n    |"),
        ("async def f()|", "async def f():\n    |"),
        ("async for x in xs|", "async for x in xs:\n    |"),
        ("async with lock|", "async with lock:\n    |"),
        ("class A(B)|", "class A(B):\n    |"),
        ("match command|", "match command:\n    |"),
        ("    case [x, *rest]|", "    case [x, *rest]:\n        |"),
        // Its brackets and strings closed first, a comment kept after.
        ("def f(a, b|", "def f(a, b):\n    |"),
        ("if s == 'x|", "if s == 'x':\n    |"),
        ("if f(a, [1|  # why", "if f(a, [1]):  # why\n    |"),
        // A head with its colon opens the body's line.
        ("if x:|", "if x:\n    |"),
        ("    def f(self):  # c|", "    def f(self):  # c\n        |"),
        // A one-line body is a complete line.
        ("if x: return y|", "if x: return y\n|"),
        // A plain statement: closed, else the next line below.
        ("print(\"a|", "print(\"a\")|"),
        ("x = [1, (2|", "x = [1, (2)]|"),
        ("d = {'a': 1|", "d = {'a': 1}|"),
        ("    x = 1|", "    x = 1\n    |"),
        ("x = lambda y: y|", "x = lambda y: y\n|"),
        ("match = 1|", "match = 1\n|"),
        ("match(x|", "match(x)|"),
        ("@decorator|", "@decorator\n|"),
        // After `return` and its kin, one level out.
        ("    return x|", "    return x\n|"),
        ("        pass|", "        pass\n    |"),
        (
            "    raise ValueError(\"bad\")|",
            "    raise ValueError(\"bad\")\n|",
        ),
        ("    break|", "    break\n|"),
    ] {
        assert_eq!(complete(before), after, "{before:?}");
    }
}

#[test]
fn complete_statement_reads_a_statement_over_several_lines() {
    for (before, after) in [
        // A head whose parameters run over lines: closed, then its `:`.
        ("def f(a,\n      b|\n", "def f(a,\n      b):\n    |\n"),
        (
            "class A(Base,\n        Mixin|\n",
            "class A(Base,\n        Mixin):\n    |\n",
        ),
        // A condition closed on the caret's line still takes the `:`.
        (
            "if (a and\n        b)|\n",
            "if (a and\n        b):\n    |\n",
        ),
        // A call whose opener ended its line: the closer on a line of its
        // own, after a trailing comma.
        (
            "result = call(\n    a,\n    b|\n",
            "result = call(\n    a,\n    b,\n)|\n",
        ),
        // A statement whose brackets close below is the line's alone.
        ("x = [\n    1|\n]\n", "x = [\n    1\n    |\n]\n"),
    ] {
        assert_eq!(complete(before), after, "{before:?}");
    }
}

#[test]
fn nothing_is_completed_inside_a_string_or_a_comment() {
    for text in [
        "x = 'abc|def'\n",
        "\"\"\"A doc|string.\"\"\"\n",
        "s = \"\"\"one\ntw|o\"\"\"\n",
        "# a comm|ent\n",
        "x = f\"{a|}\"\n",
    ] {
        let caret = text.find('|').unwrap();
        let text = text.replacen('|', "", 1);
        let tree = SyntaxTree::parse(Language::Python, &text);
        assert_eq!(
            complete_statement(Language::Python, &text, tree.as_ref(), caret, "    "),
            None,
            "{text:?}"
        );
    }
    // A docstring left open on its line is no string to close.
    assert_eq!(complete("    \"\"\"Doc|"), "    \"\"\"Doc\n    |");
}

#[test]
fn enter_after_a_head_goes_in_and_after_return_comes_out() {
    assert_eq!(
        after_line(Language::Python, "    def f(self):"),
        Step::Deeper
    );
    assert_eq!(
        after_line(Language::Python, "        return self.x"),
        Step::Shallower
    );
    assert_eq!(after_line(Language::Python, "    x = f("), Step::Same);
    assert_eq!(after_line(Language::JavaScript, "return x"), Step::Same);
}
