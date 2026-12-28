//! WEEP's Helix mode without gpui: the Helix editor's selection-first
//! modal editing as an engine over weep-text.
//!
//! Helix's documentation gives the behaviour (its keymap, its commands'
//! names, its config's `[keys]` tables) and the real editor is the oracle
//! (`tests/real_hx.rs` drives `hx` in a PTY when it is on PATH); none of
//! its code is here. [`Helix`] holds what every view shares (registers,
//! keymaps, options, a macro being recorded); a [`HelixView`] per editor
//! view holds its mode and its selections, each a [`Range`] with an anchor
//! and a head. [`Helix::feed`] takes a [`Key`] and returns an [`Outcome`]:
//! whether the key was taken and the [`Effect`]s only the app can carry
//! out.
//!
//! The keys, effects, viewport and caret shapes are weep-vim's own types,
//! so an app carries both modes through one path; the engines share
//! nothing else but weep-vim's plain helpers (text objects, bracket scans,
//! the number under a caret).

mod commands;
mod config;
mod engine;
mod insert;
pub mod keymap;
pub mod movement;
mod persist;
mod prompt;
pub mod text;

pub use commands::{Command, COMMANDS};
pub use config::Listed;
pub use engine::{
    Completions, Context, Helix, HelixView, Info, Listing, Mode, ObjectKind, Options, ShellError,
    Syntax, Wants, KEY_TIME, MAX_COUNTED, MAX_MADE,
};
pub use keymap::{key_name, keys_text, parse_key, parse_keys, Binding, Keymaps, Menu};
pub use persist::REGISTER_LIMIT;
pub use prompt::{complete, reflow, OPTION_KEYS, TYPABLE};
pub use text::Range;
pub use weep_vim::{
    CaretShape, CommandLineView, Effect, Focus, Key, KeyCode, Outcome, ScrollTo, Viewport,
};
