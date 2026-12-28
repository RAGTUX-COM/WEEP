//! Dockerfiles (the Docker pack, `docs/docker.md`) on
//! tree-sitter-containerfile: WEEP's own highlight query on Fleet's keys
//! (estimates: a Dockerfile in Fleet was not measured) and a file's
//! stages as its symbols. The shell text of a `RUN` is not parsed: WEEP has
//! no shell grammar.

use crate::symbols::{symbol, Symbol, SymbolKind};
use tree_sitter::Node;

pub(crate) const HIGHLIGHTS: &str = r#"
[
  "FROM" "AS" "RUN" "CMD" "LABEL" "EXPOSE" "ENV" "ADD" "COPY" "ENTRYPOINT"
  "VOLUME" "USER" "WORKDIR" "ARG" "ONBUILD" "STOPSIGNAL" "HEALTHCHECK"
  "SHELL" "MAINTAINER" "CROSS_BUILD"
] @keyword

(comment) @comment

(image_name) @type
(image_tag) @string
(image_digest) @string
(image_alias) @variable

[(double_quoted_string) (single_quoted_string) (json_string)] @string
(heredoc_block) @string
[(heredoc_marker) (heredoc_end)] @label

(param) @attribute
(mount_param) @attribute

(arg_pair name: (unquoted_string) @variable)
(env_pair name: (unquoted_string) @variable)
(label_pair key: (_) @property)
(expose_port) @number

(expansion ["$" "{" "}"] @punctuation.special)
(variable) @variable
"#;

/// A Dockerfile's stages, one symbol each: named by its `AS`, else by the
/// image it starts from.
pub(crate) fn walk(root: Node<'_>, text: &str, out: &mut Vec<Symbol>) {
    let mut cursor = root.walk();
    for from in root
        .named_children(&mut cursor)
        .filter(|n| n.kind() == "from_instruction")
    {
        let mut inner = from.walk();
        let children: Vec<Node<'_>> = from.named_children(&mut inner).collect();
        let named = |kind: &str| children.iter().find(|c| c.kind() == kind).copied();
        let Some(at) = named("image_alias").or_else(|| named("image_spec")) else {
            continue;
        };
        let name = text.get(at.byte_range()).unwrap_or("").to_string();
        out.push(symbol(at, name, None, SymbolKind::Module, from, 0, None));
    }
}
