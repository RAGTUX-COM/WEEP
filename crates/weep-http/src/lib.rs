//! WEEP's HTTP client without gpui (`docs/http.md`): `.http` and `.rest`
//! files whose requests run on the user's click.
//!
//! - [`parse`]: a request file read tolerantly, every part with its chars.
//! - [`env`]: `http-client.env.json` and `http-client.private.env.json`,
//!   the private one only ever read and its values marked.
//! - [`resolve`]: a request as it goes out, or why it is not sent.
//! - [`send`]: the sender, a worker thread answered through `poll`.
//! - [`show`]: a response as the text a tab shows, and a run's output as
//!   a document of its responses.
//! - [`edit`]: editing help as plain functions: completion, the name at
//!   a caret, the names nothing gives a value. Names only, never a value.
//! - [`rows`]: WEEP's own run.json type `weep.http` and a file's run icons.
//! - [`call`] and [`launcher`]: the process a `weep.http` row starts, WEEP
//!   itself called with `--weep-http`, which prints the response into the
//!   run tab; stopping the run kills it, which ends the request.
//!
//! Nothing here sends anything by itself: [`send::send`] and the launcher
//! are the only ways out, and the app calls them on a click alone. No
//! cookie jar, no history and no response file is written.

pub mod call;
pub mod edit;
pub mod env;
pub mod launcher;
pub mod parse;
pub mod resolve;
pub mod rows;
pub mod send;
pub mod show;

pub use call::Call;
pub use env::{Environments, Variables};
pub use parse::{parse, HttpFile, Pick, Request};
pub use resolve::{resolve, Options, Refusal, Resolved, Source};
pub use send::{send, Body, Outcome, Response, Settings};
