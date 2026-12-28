//! Dockerfiles: which files are theirs, the grammar's tree, the highlight
//! query on Fleet's keys, the folds and the stages as symbols.

use std::path::Path;
use weep_syntax::{Highlighter, Language, SyntaxTree};

const DOCKERFILE: &str = r#"# syntax=docker/dockerfile:1
ARG VERSION=3.20
FROM --platform=linux/amd64 alpine:${VERSION} AS build
ENV NAME="weep" MODE=dev
LABEL cc.weep.test=1
RUN --mount=type=cache,target=/root echo hello \
    && echo more \
    # a comment inside
    && true
COPY <<EOF /etc/x
text
EOF
EXPOSE 8080

FROM scratch
COPY --from=build /bin/sh /bin/sh
CMD ["/bin/sh", "-c", "true"]
"#;

fn at(needle: &str) -> usize {
    DOCKERFILE
        .find(needle)
        .unwrap_or_else(|| panic!("{needle}"))
}

fn paint(needle: &str) -> Vec<&'static str> {
    let spans = Highlighter::new().highlight(Language::Dockerfile, DOCKERFILE.as_bytes());
    let at = at(needle);
    spans
        .iter()
        .filter(|s| s.range.start <= at && at < s.range.end)
        .map(|s| s.attribute)
        .collect()
}

#[test]
fn dockerfiles_by_name_and_extension() {
    for path in [
        "Dockerfile",
        "x/Dockerfile.dev",
        "api.dockerfile",
        "Containerfile",
    ] {
        let language = Language::from_path(Path::new(path));
        assert_eq!(language, Some(Language::Dockerfile), "{path}");
    }
    // A Compose file is a language of the table on the YAML pack's grammar.
    let compose = Language::from_path(Path::new("compose.yaml"));
    assert_eq!(compose, Some(Language::Yaml));
    assert_eq!(Language::Dockerfile.line_comment(), Some("# "));
    assert_eq!(
        Language::from_fence("dockerfile"),
        Some(Language::Dockerfile)
    );
}

#[test]
fn the_sample_parses_whole() {
    let tree = SyntaxTree::parse(Language::Dockerfile, DOCKERFILE).unwrap();
    let root = tree.tree().root_node();
    assert!(!root.has_error(), "{}", root.to_sexp());
}

#[test]
fn its_parts_take_fleets_keys() {
    for (needle, key) in [
        ("# syntax", "comment"),
        ("ARG", "keyword"),
        ("VERSION=", "identifier.variable"),
        ("FROM --", "keyword"),
        ("--platform", "metadata"),
        ("alpine", "identifier.type"),
        ("VERSION}", "identifier.variable"),
        ("AS build", "keyword"),
        ("\"weep\"", "string"),
        ("cc.weep.test", "identifier.field"),
        ("--mount", "metadata"),
        ("# a comment inside", "comment"),
        ("8080", "number"),
        ("\"-c\"", "string"),
    ] {
        assert_eq!(paint(needle), [key], "{needle}");
    }
    // A RUN's shell text is plain.
    assert!(paint("echo hello").is_empty());
}

#[test]
fn stages_are_symbols_and_long_instructions_fold() {
    let tree = SyntaxTree::parse(Language::Dockerfile, DOCKERFILE).unwrap();
    let names: Vec<String> = tree
        .symbols(DOCKERFILE)
        .into_iter()
        .map(|s| s.name)
        .collect();
    assert_eq!(names, ["build", "scratch"]);
    let folds = tree.folds(DOCKERFILE);
    let rows: Vec<(usize, usize)> = folds.iter().map(|f| (f.start_row, f.end_row)).collect();
    assert_eq!(rows, [(5, 8), (9, 11)]);
}
