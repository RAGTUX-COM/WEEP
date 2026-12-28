//! A language's console, the tool behind Fleet's `python/console/new-tool`
//! and `python/console/jump-to-tool` (the Python pack, `docs/python.md`,
//! "The console") and behind WEEP's own F# Interactive (the C# and F#
//! pack's rung 6, `docs/csharp.md`), free of gpui.
//!
//! The console is WEEP's own, not the interpreter's REPL in a terminal: an
//! input field with its history over a process on pipes. Python's
//! interpreter runs a small driver of WEEP's, which runs what the console
//! sends it and frames what it writes back ([`frame`]); F# Interactive runs
//! as it is, a sentinel after each entry telling its end ([`sentinel`]).
//! The console decides itself when an entry is whole (the language's
//! `needs_more`), keeps the typed history ([`History`]) and paints the
//! input; the session ([`Session`]) is the process: start, send, answer
//! `input()`, interrupt, kill, and its events.
//!
//! - [`frame`]: the protocol both ways, and the reader of the
//!   interpreter's output (frames among raw bytes, split anywhere).
//! - [`session`]: the process under the workspace's toolchain.
//! - [`sentinel`]: a REPL with no driver: its prompt taken out, the end of
//!   an entry from both streams.
//! - [`history`]: the entries typed, walked with Up and Down, and kept in
//!   a file between runs.
//! - [`complete`]: completion in the field, from the running process.
//! - [`transcript`]: what the console shows, as plain data.
//! - [`python`]: Python's driver, the command that starts it, when an
//!   entry needs another line, the indent of that line, the statement at a
//!   line of a file.
//! - [`fsharp`]: F# Interactive's command, its sentinel, the same reading
//!   of F# text.

pub mod complete;
pub mod frame;
pub mod fsharp;
pub mod history;
pub mod python;
pub mod sentinel;
pub mod session;
pub mod transcript;

pub use complete::Completion;
pub use frame::{Event, Status};
pub use history::History;
pub use session::{Protocol, Session, Spec};
pub use transcript::Transcript;

/// `text` with the indent its lines share taken off (blank lines don't
/// count), as Python's `textwrap.dedent`: a selection sent from inside a
/// body runs at the top level.
pub fn dedent(text: &str) -> String {
    let common = text
        .split('\n')
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let n = l.len() - l.trim_start_matches([' ', '\t']).len();
            &l[..n]
        })
        .reduce(|a, b| {
            let n = a
                .chars()
                .zip(b.chars())
                .take_while(|(x, y)| x == y)
                .map(|(x, _)| x.len_utf8())
                .sum();
            &a[..n]
        })
        .unwrap_or("")
        .to_string();
    text.split('\n')
        .map(|l| {
            l.strip_prefix(common.as_str())
                .unwrap_or(l.trim_start_matches([' ', '\t']))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The first line at or after `from` (0-based) of `text` that starts a
/// statement by `starts` (the language's own rule: for each line the first
/// line of the statement at it, read in one pass): where the caret goes
/// after the statement before it was sent to the console. `None` at the
/// text's end.
pub fn next_statement(
    text: &str,
    from: usize,
    starts: fn(&str) -> Vec<Option<usize>>,
) -> Option<usize> {
    let starts = starts(text);
    (from..starts.len()).find(|line| starts[*line].is_some_and(|start| start >= from))
}
