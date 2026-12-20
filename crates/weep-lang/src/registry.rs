//! The table as a run holds it (`docs/plugins.md`, step 1): the bundled
//! rows, those still written in Rust and those of the bundled packs'
//! `languages.toml`, and the rows of the user's packs, put together once
//! at start and read by every lookup.
//!
//! `weep_pack` puts it together and hands it to [`install`] before
//! anything reads it. Whatever reads it first without that (a library's
//! tests, a tool that never calls `install`) gets the bundled table with
//! every bundled pack enabled, which is the table WEEP had before packs.
//! Once read or installed it stays for the run: a change of the packs
//! takes effect at the next start.
//!
//! The rows are leaked to `'static` (`Vec::leak`): the table is made once
//! a run, and every lookup hands out `&'static` rows as it did when they
//! were Rust's statics.

use std::ops::Deref;
use std::sync::OnceLock;

use crate::formatters::Formatter;
use crate::{parse_rows, Language, Rows, Server};

/// A pack bundled with WEEP: its files, compiled in.
#[derive(Debug)]
pub struct Bundled {
    /// The pack's id, its folder's name under `packs/`.
    pub id: &'static str,
    /// Its `pack.toml`, read by `weep_pack`.
    pub manifest: &'static str,
    /// Its `languages.toml`.
    pub languages: &'static str,
}

/// A piece of the bundled table, in the table's order.
#[derive(Debug)]
pub enum Part {
    /// Rows still written in Rust (`table.rs`), until their pack moves.
    Rust {
        languages: &'static [Language],
        servers: &'static [Server],
        formatters: &'static [Formatter],
    },
    /// A bundled pack's rows.
    Pack(&'static Bundled),
}

/// The bundled table's parts, in its order ([`Rows::bundled`] puts them
/// together).
pub fn bundled_parts() -> &'static [Part] {
    crate::table::PARTS
}

/// The packs bundled with WEEP, in the table's order.
pub fn bundled_packs() -> &'static [Bundled] {
    crate::table::PACKS
}

impl Rows {
    /// The bundled table without the bundled packs `skip` names (the
    /// user's `weep.packs.disabled`), in its order.
    ///
    /// Panics on a bundled pack whose `languages.toml` cannot be read:
    /// a test reads every one (`the_bundled_packs_are_read`).
    pub fn bundled(skip: impl Fn(&str) -> bool) -> Rows {
        let mut rows = Rows::default();
        for part in crate::table::PARTS {
            match part {
                Part::Rust {
                    languages,
                    servers,
                    formatters,
                } => {
                    rows.languages.extend(languages.iter().cloned());
                    rows.servers.extend(servers.iter().cloned());
                    rows.formatters.extend(formatters.iter().cloned());
                }
                Part::Pack(pack) if !skip(pack.id) => {
                    let read = parse_rows(pack.languages)
                        .unwrap_or_else(|e| panic!("the bundled pack {}: {e}", pack.id));
                    rows.extend(read);
                }
                Part::Pack(_) => {}
            }
        }
        rows
    }

    /// These rows with `more` after them.
    pub fn extend(&mut self, more: Rows) {
        self.languages.extend(more.languages);
        self.servers.extend(more.servers);
        self.formatters.extend(more.formatters);
    }
}

struct Table {
    languages: &'static [Language],
    servers: &'static [Server],
    formatters: &'static [Formatter],
}

impl Table {
    fn leak(rows: Rows) -> Table {
        Table {
            languages: rows.languages.leak(),
            servers: rows.servers.leak(),
            formatters: rows.formatters.leak(),
        }
    }
}

static TABLE: OnceLock<Table> = OnceLock::new();

fn table() -> &'static Table {
    TABLE.get_or_init(|| Table::leak(Rows::bundled(|_| false)))
}

/// The table was read or installed already; it stays as it is for the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlreadyInUse;

/// Makes `rows` the table for the rest of the run: once, at start, before
/// anything reads it.
pub fn install(rows: Rows) -> Result<(), AlreadyInUse> {
    if TABLE.get().is_some() {
        return Err(AlreadyInUse);
    }
    TABLE.set(Table::leak(rows)).map_err(|_| AlreadyInUse)
}

/// Every language WEEP knows, in the table's order.
pub fn languages() -> &'static [Language] {
    table().languages
}

/// Every language server WEEP knows.
pub fn servers() -> &'static [Server] {
    table().servers
}

/// Every formatter, in the order a reformat runs them.
pub fn formatters() -> &'static [Formatter] {
    table().formatters
}

/// The table's rows of one kind, as [`crate::LANGUAGES`] and its kin hand
/// them out: what was a `static` slice before the table could be loaded,
/// so `for row in LANGUAGES` and `LANGUAGES.iter()` still read as they did.
#[derive(Clone, Copy)]
pub struct Every<T: 'static>(pub(crate) fn() -> &'static [T]);

impl<T> Every<T> {
    pub fn iter(self) -> std::slice::Iter<'static, T> {
        (self.0)().iter()
    }
}

impl<T> Deref for Every<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        (self.0)()
    }
}

impl<T> IntoIterator for Every<T> {
    type Item = &'static T;
    type IntoIter = std::slice::Iter<'static, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
