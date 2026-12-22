//! A language's console, the tool behind Fleet's `python/console/new-tool`
//! and `python/console/jump-to-tool` (the Python pack, `docs/python.md`,
//! "The console"), free of gpui.
//!
//! The console is WEEP's own, not the interpreter's REPL in a terminal: the
//! interpreter runs a small driver of WEEP's on its pipes, which runs what
//! the console sends it and frames what it writes back ([`frame`]). The
//! console decides itself when an entry is whole ([`python::needs_more`]),
//! keeps the typed history ([`History`]) and paints the input; the session
//! ([`Session`]) is the process: start, send, answer `input()`, interrupt,
//! kill, and its events.
//!
//! - [`frame`]: the protocol both ways, and the reader of the
//!   interpreter's output (frames among raw bytes, split anywhere).
//! - [`session`]: the process under the workspace's toolchain.
//! - [`history`]: the entries typed, walked with Up and Down.
//! - [`transcript`]: what the console shows, as plain data.
//! - [`python`]: Python's driver, the command that starts it, when an
//!   entry needs another line, the indent of that line, the statement at a
//!   line of a file, a selection's common indent taken off.

pub mod frame;
pub mod history;
pub mod python;
pub mod session;
pub mod transcript;

pub use frame::{Event, Status};
pub use history::History;
pub use session::{Session, Spec};
pub use transcript::Transcript;
