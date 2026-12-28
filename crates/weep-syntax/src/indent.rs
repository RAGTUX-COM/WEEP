//! Where the line after a line starts, by its language's own rule: what a
//! language says beyond the brackets, which `weep-text`'s indenter already
//! follows for every language (a line ending in `{`, `(` or `[` opens one
//! level deeper there).
//!
//! Python's blocks have no brackets: a head ends in `:` and its body is
//! the lines indented below it, and a body ends where the code says so
//! (`return`, `pass`, `raise`, `break`, `continue` leave nothing after them
//! in it). Enter after such a line puts the caret where the next line of
//! code goes, as IntelliJ's Python editor does (Fleet's own is unprobed:
//! an estimate, `docs/fleet-probe.md`). F#'s blocks go by indentation as
//! Python's do: a binding's head ends in `=`, a match arm's in `->`, and
//! `then`, `do`, `with` open what follows (an estimate too). Go's `case`
//! and `default` clauses have no brackets either: their bodies stand one
//! level in (gofmt's), so Enter after a clause's `:` goes one level in (an
//! estimate of the IDEs' Go editor, Fleet's unprobed).

use crate::Language;

/// How the line after a line stands to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// At the line's own indentation (the brackets' rule aside).
    Same,
    /// One level deeper: the line opens a body.
    Deeper,
    /// One level out: the line ends its body.
    Shallower,
    /// `columns` spaces past the line's own indentation, a level deeper
    /// still where the line opens a body there, with `text` written: a YAML
    /// list's item, whose content stands past its dash.
    Under {
        columns: usize,
        deeper: bool,
        text: &'static str,
    },
}

/// The indentation a file of `language` gets where neither its own lines
/// nor an `.editorconfig` say one: YAML's two spaces (VS Code's for it; an
/// estimate of Fleet's), whatever `editor.tabSize` says. None: the
/// settings'.
pub fn own_width(language: Language) -> Option<usize> {
    (language == Language::Yaml).then_some(2)
}

/// Whether `language` is never indented with tabs: YAML forbids them.
pub fn never_tabs(language: Language) -> bool {
    language == Language::Yaml
}

/// What `language` says of the line after `line` (the text of a row before
/// the caret, its indentation included) when Enter breaks it there. `Same`
/// for every language but Python, and for a Python line that leaves a
/// bracket or a string open: the brackets' rule is the indenter's own.
/// YAML's rule is `crate::yaml`'s (`key:` opens a level, a list goes on).
/// F#'s offside blocks open one level deeper after a line ending in `=`,
/// `->` or `<-` or in a word that starts a block (`then`, `else`, `do`,
/// `with`, `try`, `finally`, `function`; `crate::dotnet`).
pub fn after_line(language: Language, line: &str) -> Step {
    match language {
        Language::Python => crate::python::step_after(line),
        Language::FSharp | Language::FSharpSignature => crate::dotnet::fsharp_step_after(line),
        Language::Go => crate::go::step_after(line),
        Language::Yaml => crate::yaml::step_after(line),
        Language::Bash => crate::shell::step_after(line),
        Language::Fish => crate::shell::fish_step_after(line),
        _ => Step::Same,
    }
}

/// The indentation of the line after `line`, whose own is `indent`, with
/// `unit` one level: [`after_line`]'s step taken. One level out of a line
/// with less than a level keeps none.
pub fn next_indent(language: Language, line: &str, indent: &str, unit: &str) -> String {
    match after_line(language, line) {
        Step::Same => indent.to_string(),
        Step::Deeper => format!("{indent}{unit}"),
        Step::Shallower => outdented(indent, unit).to_string(),
        Step::Under {
            columns,
            deeper,
            text,
        } => {
            let more = if deeper { unit } else { "" };
            format!("{indent}{}{more}{text}", " ".repeat(columns))
        }
    }
}

/// `indent` one level out: a `unit` or a tab off its end, else as many
/// spaces as a unit has.
fn outdented<'a>(indent: &'a str, unit: &str) -> &'a str {
    if let Some(out) = indent.strip_suffix(unit) {
        return out;
    }
    if let Some(out) = indent.strip_suffix('\t') {
        return out;
    }
    let spaces = indent.len() - indent.trim_end_matches(' ').len();
    &indent[..indent.len() - spaces.min(unit.len().max(1))]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_lines_open_and_close_bodies() {
        let py = |line: &str| after_line(Language::Python, line);
        for (line, step) in [
            ("def f(x):", Step::Deeper),
            ("    if x > 1:  # a comment", Step::Deeper),
            ("else:", Step::Deeper),
            ("class A(B, metaclass=M):", Step::Deeper),
            ("    return x", Step::Shallower),
            ("    return", Step::Shallower),
            ("        pass", Step::Shallower),
            ("    raise ValueError('bad')", Step::Shallower),
            ("    break", Step::Shallower),
            ("    continue  # next", Step::Shallower),
            ("    x = 1", Step::Same),
            ("    returned = 1", Step::Same),
            ("    pass_through()", Step::Same),
            // An open bracket is the indenter's: its rule, not this one.
            ("    return f(", Step::Same),
            ("    if f(a,", Step::Same),
            ("    x = {'a':", Step::Same),
            // A `:` in a string or a comment ends nothing.
            ("    x = 'a:'", Step::Same),
            ("    x = 1  # see:", Step::Same),
            // A string left open goes on below.
            ("    s = \"\"\"doc:", Step::Same),
            ("", Step::Same),
        ] {
            assert_eq!(py(line), step, "{line:?}");
        }
        // Every other language leaves it to the brackets.
        assert_eq!(after_line(Language::Rust, "if x {"), Step::Same);
        assert_eq!(after_line(Language::Toml, "a = 1 # return:"), Step::Same);
    }

    #[test]
    fn the_next_indent_takes_the_step() {
        let next = |line: &str, indent: &str| next_indent(Language::Python, line, indent, "    ");
        assert_eq!(next("    if x:", "    "), "        ");
        assert_eq!(next("    return x", "    "), "");
        assert_eq!(next("        pass", "        "), "    ");
        assert_eq!(next("    x = 1", "    "), "    ");
        assert_eq!(next("return", ""), "");
        assert_eq!(next("\tpass", "\t"), "");
        assert_eq!(next("  pass", "  "), "");
    }
}
