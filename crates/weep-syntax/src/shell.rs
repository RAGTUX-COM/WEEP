//! The shell pack (`docs/shell.md`): Bash on tree-sitter-bash, fish on
//! tree-sitter-fish and PowerShell on tree-sitter-pwsh. A `#!` line is a
//! comment in all. Zsh is a pack of its own, installed by who wants it.
//!
//! The colours are Fleet's as measured (`docs/fleet-probe.md`, "Shell: the
//! colours of a file"): one scheme for `.sh`, Bash and fish, another
//! for PowerShell. An option, `source` and an operator are the text's
//! colour there, so they get no key or one of that colour. What Fleet
//! paints inside one node, or over all of one, is [`marks`]'.

use crate::indent::Step;
use crate::structure::{line_region_fold, Fold};
use crate::symbols::{symbol, Symbol, SymbolKind};
use crate::{Language, Source, Span};
use std::ops::Range;
use tree_sitter::{Node, Tree};

pub(crate) const BASH: &str = r##"
(comment) @comment

[(string) (raw_string) (ansi_c_string) (heredoc_body)] @string
; Code inside a string is no string.
[(command_substitution) (expansion)] @embedded
((number) @number (#match? @number "^[0-9]"))
((word) @number (#match? @number "^0x[0-9A-Fa-f]+$"))
(brace_expression (number) @embedded)
(file_descriptor) @number

(function_definition name: (word) @function.declaration)
((command_name (word) @function) (#not-any-of? @function "source" "." "test" "let" "eval"))
((command_name (word) @keyword) (#any-of? @keyword "test" "let" "eval"))
(variable_name) @variable
(special_variable_name) @variable

[
  "if" "then" "elif" "else" "fi" "for" "in" "do" "done" "while" "until"
  "case" "esac" "select" "function" "[[" "]]" ";;" "!"
] @keyword
["declare" "typeset" "export" "readonly" "local" "unset"] @function
["|" "|&" "||" "&&" "&" ">" ">>" "<" "<<" "<<<" "&>" ">&" "=" "+="] @operator
(simple_expansion "$" @variable)
(expansion ((variable_name) @number (#match? @number "^[0-9]+$")))
"##;

/// fish, in the same scheme: Fleet reads it as Bash and paints its own
/// words by chance, so what they are decides here.
pub(crate) const FISH: &str = r##"
(comment) @comment
[(double_quote_string) (single_quote_string)] @string
(command_substitution) @embedded
((integer) @number (#match? @number "^[0-9]"))

(function_definition name: [(word) (concatenation)] @function.declaration)
((command name: (word) @function) (#not-any-of? @function "source" "." "test" "eval"))
((command name: (word) @keyword) (#any-of? @keyword "test" "eval"))
(variable_expansion) @variable
(variable_name) @variable

[
  "function" "end" "if" "else" "switch" "case" "while" "for" "in" "begin"
  "and" "or" "not" "!"
] @keyword
["return" (break) (continue)] @function
["|" "&|" "2>|" "&" "&&" "||" (direction) (stream_redirect)] @operator
"##;

/// PowerShell: the numbers violet, the operators in the keywords' colour,
/// `function` in a type's, only a Verb-Noun command a call.
pub(crate) const POWERSHELL: &str = r##"
(comment) @comment
(string_literal) @string

[(integer_literal) (real_literal)] @constant
((integer_literal) @keyword (#match? @keyword "(?i)^[0-9]+[kmgtp]b$"))
(variable) @variable
((variable) @constant (#match? @constant "(?i)^\\$(true|false|null)$"))

(type_spec) @type
(class_attribute) @type
; A generic's brackets, and a class's base, are the text's colour.
(generic_type_name "[" @embedded)
(type_spec "]" @embedded)
(class_statement (type_spec) @embedded)
(attribute_name) @function
(attribute_name (type_spec) @function)
["function" "filter" "workflow"] @type
(function_statement "function" . (function_name) @text.strong)
(class_statement . (simple_name) @text.strong)

((command_name) @function (#match? @function "^[A-Za-z]+-[A-Za-z0-9]+$"))
((command_name) @keyword (#any-of? @keyword "%" "?"))

[
  "if" "elseif" "else" "for" "foreach" "in" "while" "do" "until" "switch"
  "try" "catch" "finally" "throw" "trap" "return" "exit" "break" "continue"
  "param" "begin" "process" "end" "clean" "dynamicparam" "using" "namespace"
  "data" "parallel" "sequence" "inlinescript"
] @keyword
[
  (assignment_operator) (comparison_operator) (format_operator)
  (file_redirection_operator) (merging_redirection_operator)
  (command_invocation_operator)
  "=" "+" "-" "*" "/" "\\" "%" ".." "," "|" "||" "&&" "!" "++" "--" "??"
  "-not" "-bnot" "-and" "-or" "-xor" "-band" "-bor" "-bxor" "-split" "-join"
] @keyword
(ternary_expression "?" @keyword)
((switch_clause_condition) @keyword (#match? @keyword "(?i)^default$"))
; A number's own sign.
(expression_with_unary_operator
  "-" @constant . (unary_expression [(integer_literal) (real_literal)]))
"##;

/// The span keys [`marks`] lays.
const KEYWORD: &str = "keyword";
const STRING: &str = "string";
const TYPE: &str = "identifier.type";
const COMMENT: &str = "comment";
const CONSTANT: &str = "identifier.constant";

/// Where the `..` of a range of two whole numbers (`1..3`) is in `word`.
fn range_dots(word: &[u8]) -> Option<usize> {
    let dots = word.iter().position(|b| *b == b'.')?;
    let digits = |w: &[u8]| !w.is_empty() && w.iter().all(u8::is_ascii_digit);
    let rest = word[dots..].strip_prefix(b"..")?;
    (digits(&word[..dots]) && digits(rest)).then_some(dots)
}

/// What Fleet paints that no query can say, over the bytes `range`, in the
/// text's order and never one inside another:
///
/// - the `$` of `${x}`, `$(x)` and `$((x))` in the keyword's colour (their
///   openers are one token);
/// - a here-document's text all string, with what it expands; so are
///   PowerShell's strings and here-strings;
/// - PowerShell's `-` of a parameter and `@` of `@{` and `@(` in the
///   operators' colour, its `class` (no token of the grammar's) and its
///   `#requires` line, and a range (`1..3`).
pub(crate) fn marks<S: Source + ?Sized>(
    language: Language,
    tree: &Tree,
    source: &S,
    range: Range<usize>,
) -> Vec<Span> {
    let powershell = language == Language::PowerShell;
    let mut out = Vec::new();
    let mut cursor = tree.root_node().walk();
    'walk: loop {
        let node = cursor.node();
        let all = node.byte_range();
        if all.end > range.start && all.start < range.end {
            let first = |n: usize| all.start..(all.start + n).min(all.end);
            // A token may hold the blanks before it (in a string).
            let dollar = || {
                let token = crate::go::bytes(source, all.clone());
                let at = all.start + token.iter().position(|b| *b == b'$')?;
                Some((at..at + 1, KEYWORD, true))
            };
            // `1..3` is a command's name to the grammar.
            if powershell && node.kind() == "command_name" {
                let word = crate::go::bytes(source, all.clone());
                if let Some(dots) = range_dots(&word) {
                    let dots = all.start + dots;
                    for (at, attribute) in [
                        (all.start..dots, CONSTANT),
                        (dots..dots + 2, KEYWORD),
                        (dots + 2..all.end, CONSTANT),
                    ] {
                        let cut = at.start.max(range.start)..at.end.min(range.end);
                        if cut.start < cut.end {
                            out.push(Span {
                                range: cut,
                                attribute,
                            });
                        }
                    }
                }
            }
            let mark = match (powershell, node.kind()) {
                (false, "heredoc_body") => Some((all.clone(), STRING, true)),
                (false, "${" | "$(" | "$((") => dollar(),
                (true, "string_literal") => Some((all.clone(), STRING, true)),
                (true, "requires_statement") => Some((all.clone(), COMMENT, true)),
                (true, "command_parameter") => Some((first(1), KEYWORD, true)),
                (true, "@{" | "@(") => Some((first(1), KEYWORD, true)),
                (true, "class_statement") => {
                    let word = crate::go::bytes(source, first(5));
                    word.eq_ignore_ascii_case(b"class")
                        .then(|| (first(5), TYPE, false))
                }
                _ => None,
            };
            let whole = matches!(mark, Some((_, _, true)));
            if let Some((at, attribute, _)) = mark {
                let cut = at.start.max(range.start)..at.end.min(range.end);
                if cut.start < cut.end {
                    out.push(Span {
                        range: cut,
                        attribute,
                    });
                }
            }
            if !whole && cursor.goto_first_child() {
                continue;
            }
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                break 'walk;
            }
        }
    }
    out
}

/// The functions of a script, those inside another's body a level deeper;
/// PowerShell's classes and enums too, with their members.
pub(crate) fn walk(root: Node<'_>, text: &str, out: &mut Vec<Symbol>) {
    functions(root, text, 0, 0, out);
}

/// What a PowerShell node declares, and the kind of the child that names it.
fn declares(kind: &str) -> Option<(SymbolKind, &'static str)> {
    Some(match kind {
        "function_statement" => (SymbolKind::Function, "function_name"),
        "class_statement" => (SymbolKind::Class, "simple_name"),
        "enum_statement" => (SymbolKind::Enum, "simple_name"),
        "class_method_definition" => (SymbolKind::Method, "simple_name"),
        "class_property_definition" => (SymbolKind::Field, "variable"),
        "enum_member" => (SymbolKind::Variant, "simple_name"),
        _ => return None,
    })
}

/// How deep in the tree functions are looked for: a script's nest a few
/// deep, and a broken one's tree may be thousands.
const DEEPEST: usize = 200;

fn functions(node: Node<'_>, text: &str, depth: usize, down: usize, out: &mut Vec<Symbol>) {
    if down > DEEPEST {
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        let mut inside = depth;
        if child.kind() == "function_definition" {
            let mut names = child.walk();
            for name in child.children_by_field_name("name", &mut names) {
                let word = text.get(name.byte_range()).unwrap_or("").to_string();
                if !word.is_empty() {
                    let kind = SymbolKind::Function;
                    out.push(symbol(name, word, None, kind, child, depth, None));
                }
            }
            inside += 1;
        } else if let Some((kind, named)) = declares(child.kind()) {
            let mut parts = child.walk();
            let name = child.named_children(&mut parts).find(|c| c.kind() == named);
            if let Some(name) = name {
                let word = text.get(name.byte_range()).unwrap_or("").to_string();
                out.push(symbol(name, word, None, kind, child, depth, None));
                inside += 1;
            }
        }
        functions(child, text, inside, down + 1, out);
    }
}

/// A loop, a branch, a `case` and its patterns and a here-document over
/// several lines, from the end of the first. What stands between brackets
/// (a function's body, a group, an array) folds by them, as in every
/// language.
pub(crate) fn fold(node: Node<'_>, text: &str) -> Option<Fold> {
    match node.kind() {
        "if_statement"
        | "elif_clause"
        | "else_clause"
        | "for_statement"
        | "c_style_for_statement"
        | "select_statement"
        | "terse_for_statement"
        | "while_statement"
        | "case_statement"
        | "case_item"
        | "heredoc_redirect" => line_region_fold(node, text),
        _ => None,
    }
}

/// fish: everything that ends in `end`, and the branches inside, from the
/// end of the first line.
pub(crate) fn fold_fish(node: Node<'_>, text: &str) -> Option<Fold> {
    match node.kind() {
        "function_definition"
        | "if_statement"
        | "else_if_clause"
        | "else_clause"
        | "for_statement"
        | "while_statement"
        | "switch_statement"
        | "case_clause"
        | "begin_statement" => line_region_fold(node, text),
        _ => None,
    }
}

/// PowerShell: a declaration by its braces, which follow its name; a
/// here-string, a `<# #>` comment, a hashtable and an array from the end of
/// the first line. A block's own braces fold as in every language.
pub(crate) fn fold_powershell(node: Node<'_>, text: &str) -> Option<Fold> {
    match node.kind() {
        "function_statement"
        | "class_statement"
        | "enum_statement"
        | "class_method_definition"
        | "switch_body" => crate::jvm::braces_fold(node),
        "expandable_here_string_literal"
        | "verbatim_here_string_characters"
        | "comment"
        | "hash_literal_expression"
        | "array_expression"
        | "sub_expression" => line_region_fold(node, text),
        _ => None,
    }
}

/// Enter in fish: a level in after a line that opens a block it does not
/// end (`function`, `if`, `while`, `for`, `switch`, `begin`), and after
/// `else` and `case`.
pub(crate) fn fish_step_after(line: &str) -> Step {
    let code = without_comment(line);
    let mut open = 0i32;
    for part in words_of_commands(code) {
        let mut words = part.split_whitespace();
        // `and begin`, `not if …`: the word after decides.
        let word = words.find(|w| !matches!(*w, "and" | "or" | "not" | "!"));
        match word {
            Some("function" | "if" | "while" | "for" | "switch" | "begin") => open += 1,
            // `else if` is one branch, not a new block.
            Some("else" | "case") => open = open.max(0) + 1,
            Some("end") => open -= 1,
            _ => {}
        }
    }
    if open > 0 {
        Step::Deeper
    } else {
        Step::Same
    }
}

/// `line` cut where a new command starts: at `;`, `|` and `&` outside
/// quotes.
fn words_of_commands(line: &str) -> Vec<&str> {
    let (mut quote, mut escaped, mut from) = (None, false, 0);
    let mut out = Vec::new();
    for (at, c) in line.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if quote == Some(c) {
            quote = None;
        } else if quote.is_none() && matches!(c, '"' | '\'') {
            quote = Some(c);
        } else if quote.is_none() && matches!(c, ';' | '|' | '&') {
            out.push(&line[from..at]);
            from = at + 1;
        }
    }
    out.push(&line[from..]);
    out
}

/// Enter in Bash after a line that opens a body goes a level in: `then`,
/// `do`, `else`, a `case`'s `in` and a pattern's `)`; after `;;` a level out. A
/// `{` or `(` is the indenter's own, by its brackets.
pub(crate) fn step_after(line: &str) -> Step {
    let code = without_comment(line).trim();
    let last = code
        .rsplit(|c: char| c.is_whitespace() || c == ';')
        .next()
        .unwrap_or("");
    let first = code.split_whitespace().next().unwrap_or("");
    if matches!(last, "then" | "do" | "else") || (last == "in" && first == "case") {
        return Step::Deeper;
    }
    if matches!(code, ";;" | ";&" | ";;&" | ";|") {
        return Step::Shallower;
    }
    // A pattern alone on its row: `start|begin)`, `*)`, `(a)`.
    let pattern = code.strip_suffix(')').is_some_and(|p| {
        let p = p.strip_prefix('(').unwrap_or(p);
        !p.is_empty() && !p.contains(['(', ')', '$', '=', '`', ';'])
    });
    if pattern && !p_is_command(code) {
        Step::Deeper
    } else {
        Step::Same
    }
}

/// Whether a line ending in `)` reads as words of a command (`(cd a)`, the
/// last row of an array) and not as a `case` pattern: words side by side
/// with no `|` between them.
fn p_is_command(code: &str) -> bool {
    let inner = code.trim_end_matches(')').trim();
    !inner.starts_with(['"', '\'']) && !inner.contains('|') && inner.contains(char::is_whitespace)
}

/// `line` up to a `#` that starts a comment: at the start or after white
/// space, outside quotes.
fn without_comment(line: &str) -> &str {
    let (mut quote, mut escaped, mut before) = (None, false, ' ');
    for (at, c) in line.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' && quote != Some('\'') {
            escaped = true;
        } else if quote == Some(c) {
            quote = None;
        } else if quote.is_none() && matches!(c, '"' | '\'') {
            quote = Some(c);
        } else if quote.is_none() && c == '#' && before.is_whitespace() {
            return &line[..at];
        }
        before = c;
    }
    line
}
