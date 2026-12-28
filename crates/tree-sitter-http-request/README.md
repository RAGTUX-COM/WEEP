# tree-sitter-http-request

A [tree-sitter](https://tree-sitter.github.io/) grammar for HTTP request
files (`.http`, `.rest`), the format of the JetBrains IDEs' HTTP client, with
a highlight query on tree-sitter's conventional capture names
(`queries/highlights.scm`). The grammar's name is `http`.

It is WEEP's own grammar, written for its editor: the tree is for
highlighting, folding and listing a file's requests, and nothing that sends a
request reads it. It is tolerant: a request still being typed, or a file
whose last line has no newline, parses without an error.

The grammar reads lines and has no external scanner. A newline is a token.
What a line is depends on where it is:

- at the top: a `request_separator` (`### name`), a `comment` (`#` or `//`,
  with a `tag` such as `# @name value` or `# @no-redirect`), a
  `variable_declaration` (`@name = value`), a `pre_request_script`
  (`< {% … %}`) or the first line of a `request` (`[METHOD] target
  [HTTP/1.1]`, the `target` going on over the indented lines under it);
- under the first line: `header`s and comments, up to a blank line;
- under the blank line: the `body`, every line up to the next `###`. A `#`,
  a `//` or a method there is the body's text. A line `< path` in it is an
  `input_file`; a line `> {% … %}` (a `response_handler` with its `script`),
  `> path` (a `handler_file`) or `>> path` (a `response_redirect`) ends it,
  and text under one of those is another `body`.

`{{name}}` is a `variable` in a target, a header's value, a file variable's
value, a path and a body.

## Working on it

`src/parser.c`, `src/grammar.json` and `src/node-types.json` are generated
(tree-sitter 0.26.8, ABI 15): change `grammar.js`, then, in this folder,

```console
$ nix-shell -p tree-sitter nodejs --run 'tree-sitter generate --abi 15 && tree-sitter test'
$ cargo test
```
