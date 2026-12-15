//! jig's command files: which files are jig's, the grammar's highlight
//! query on Fleet's keys, a recipe's body, the symbols and the folds.

use std::path::Path;
use weep_syntax::{Highlighter, Language, SymbolKind, SyntaxTree};

const JIGFILE: &str = r#"# Development tasks
set shell := ["bash", "-c"]

version := `git describe --tags`
export OUT := "out" / os()

# Database tasks
mod db

alias b := build

# Deploy a release
[group("deploy"), confirm("Deploy {{version}}?")]
deploy(
    env: "dev" | "prod",                 # Target environment
    --replicas -r: int(1..16) = 2,       # Instances to run
    --dry-run,
): (build --release) test
    # the script's own comment
    ./deploy "$env" {{--replicas}} {{env}} {{{version}}} {{{{ literal
    echo done

build(--release):
    cargo build {{--release}}

test: build
"#;

fn at(text: &str, needle: &str) -> usize {
    text.find(needle).unwrap_or_else(|| panic!("{needle}"))
}

/// The keys painting the first byte of `needle`.
fn paint(needle: &str) -> Vec<&'static str> {
    let spans = Highlighter::new().highlight(Language::Jig, JIGFILE.as_bytes());
    let at = at(JIGFILE, needle);
    spans
        .iter()
        .filter(|s| s.range.start <= at && at < s.range.end)
        .map(|s| s.attribute)
        .collect()
}

#[test]
fn a_jigfile_and_its_modules_are_jigs() {
    for path in [
        "jigfile",
        "proj/Jigfile",
        "proj/.jigfile",
        "proj/db.jig",
        "x/DB.JIG",
    ] {
        assert_eq!(
            Language::from_path(Path::new(path)),
            Some(Language::Jig),
            "{path}"
        );
    }
    assert_eq!(Language::from_path(Path::new("jigfile.txt")), None);
    assert_eq!(Language::Jig.display_name(), "jig");
    assert_eq!(Language::Jig.line_comment(), Some("# "));
    // jig's server says what is wrong, in jig's words.
    assert!(!Language::Jig.reports_syntax_errors());
}

#[test]
fn the_items_paint_on_fleets_keys() {
    assert_eq!(paint("# Development"), ["comment"]);
    assert_eq!(paint("set shell"), ["keyword"]);
    assert_eq!(paint("mod db"), ["keyword"]);
    assert_eq!(paint("alias b"), ["keyword"]);
    assert_eq!(paint("export OUT"), ["keyword"]);
    assert_eq!(paint("shell :="), ["identifier.field"]);
    assert_eq!(paint("version :="), ["identifier.variable"]);
    assert_eq!(paint("deploy(\n"), ["identifier.function.declaration"]);
    assert_eq!(paint("build --release"), ["identifier.function.call"]);
    assert_eq!(paint("test\n    #"), ["identifier.function.call"]);
    assert_eq!(paint("group("), ["metadata"]);
    assert_eq!(paint("`git"), ["string"]);
    assert_eq!(paint("\"bash\""), ["string"]);
    assert_eq!(paint("16)"), ["number"]);
    assert_eq!(paint("os()"), ["identifier.function.call"]);
}

#[test]
fn parameters_and_types_paint_as_such() {
    assert_eq!(paint("env: \"dev\""), ["identifier.parameter"]);
    assert_eq!(paint("--replicas -r"), ["identifier.parameter"]);
    assert_eq!(paint("-r:"), ["identifier.parameter"]);
    assert_eq!(paint("--dry-run,"), ["identifier.parameter"]);
    assert_eq!(paint("int(1"), ["identifier.type"]);
    assert_eq!(paint("| \"prod\""), ["punctuation.operator"]);
}

#[test]
fn a_body_is_the_scripts_text_with_jigs_interpolations() {
    // The script is plain text, its comment too: jig reads it, not the grammar.
    assert_eq!(paint("# the script's"), Vec::<&str>::new());
    assert_eq!(paint("./deploy"), Vec::<&str>::new());
    assert_eq!(paint("echo done"), Vec::<&str>::new());
    assert_eq!(paint("{{--replicas}}"), ["punctuation"]);
    assert_eq!(paint("--replicas}}"), ["identifier.parameter"]);
    assert_eq!(paint("env}} {{{"), ["identifier.variable"]);
    assert_eq!(paint("{{{version"), ["punctuation"]);
    assert_eq!(paint("{{{{ literal"), Vec::<&str>::new());
    // In a string, an interpolation is painted inside it.
    assert_eq!(paint("version}}?"), ["identifier.variable"]);
}

#[test]
fn a_jigfile_parses_whole() {
    let tree = SyntaxTree::parse(Language::Jig, JIGFILE).unwrap();
    assert!(
        !tree.tree().root_node().has_error(),
        "{}",
        tree.tree().root_node().to_sexp()
    );
}

#[test]
fn its_symbols_are_recipes_aliases_variables_and_modules() {
    let tree = SyntaxTree::parse(Language::Jig, JIGFILE).unwrap();
    let symbols = tree.symbols(JIGFILE);
    let listed: Vec<(&str, &str, SymbolKind)> = symbols
        .iter()
        .map(|s| (s.name.as_str(), s.signature.as_str(), s.kind))
        .collect();
    assert_eq!(
        listed,
        [
            ("version", "version", SymbolKind::Variable),
            ("OUT", "OUT", SymbolKind::Variable),
            ("db", "db", SymbolKind::Module),
            ("b", "b := build", SymbolKind::Function),
            (
                "deploy",
                "deploy(env, --replicas, --dry-run)",
                SymbolKind::Function
            ),
            ("build", "build(--release)", SymbolKind::Function),
            ("test", "test", SymbolKind::Function),
        ]
    );
    // Goto selects the name.
    let deploy = &symbols[4];
    assert_eq!(&JIGFILE[deploy.range.clone()], "deploy");
}
