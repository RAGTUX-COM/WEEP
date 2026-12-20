//! The table as a run holds it (`docs/plugins.md`, step 1): the bundled
//! rows, those still written in Rust and those of the bundled packs'
//! `languages.toml`, and the rows of the user's packs, put together at
//! start and read by every lookup.
//!
//! `weep_pack` puts it together and hands it to [`install`] before
//! anything reads it. Whatever reads it first without that (a library's
//! tests, a tool that never calls `install`) gets the bundled table with
//! every bundled pack enabled, which is the table WEEP had before packs.
//!
//! **Swapped, never changed.** A table is immutable once made, and its
//! rows are leaked to `'static` (`Vec::leak`): every lookup hands out
//! `&'static` rows as it did when they were Rust's statics. A change of
//! the packs while WEEP runs ([`replace`]) makes a new table and makes it
//! the current one, with the next [`generation`]; the old one stays in
//! memory for the run, so a row a caller kept is still a whole row (a
//! snapshot of the table it came from), and [`language_ever`] still finds
//! a row by id that the current table dropped. What compares rows
//! compares them by id or by value, never by address. The cost is the
//! old tables' memory, a few tens of KB each, once per change the user
//! makes; a bundled pack's rows are read once a run ([`bundled_rows`]).

use std::ops::Deref;
use std::sync::{Mutex, OnceLock, RwLock};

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

/// The rows of the bundled pack `id`, read from its `languages.toml` once a
/// run (each read leaks its strings); `None` for no bundled pack of that id.
pub fn bundled_rows(id: &str) -> Option<Result<Rows, String>> {
    static READ: OnceLock<Vec<Result<Rows, String>>> = OnceLock::new();
    let read = READ.get_or_init(|| {
        crate::table::PACKS
            .iter()
            .map(|p| parse_rows(p.languages))
            .collect()
    });
    let ix = crate::table::PACKS.iter().position(|p| p.id == id)?;
    Some(read[ix].clone())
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
                    let read = bundled_rows(pack.id)
                        .expect("a bundled pack")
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

/// The current table, `None` until first read or installed.
static CURRENT: RwLock<Option<&'static Table>> = RwLock::new(None);
/// Every table of the run, oldest first, and the current one's generation
/// (its place in the list); the writers' lock.
static ALL: Mutex<Vec<&'static Table>> = Mutex::new(Vec::new());

fn table() -> &'static Table {
    if let Some(t) = *CURRENT.read().unwrap_or_else(|e| e.into_inner()) {
        return t;
    }
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let mut current = CURRENT.write().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = *current {
        return t;
    }
    let t: &'static Table = Box::leak(Box::new(Table::leak(Rows::bundled(|_| false))));
    all.push(t);
    *current = Some(t);
    t
}

/// The table was read or installed already; it stays as it is for the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlreadyInUse;

/// Makes `rows` the table: once, at start, before anything reads it.
pub fn install(rows: Rows) -> Result<(), AlreadyInUse> {
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let mut current = CURRENT.write().unwrap_or_else(|e| e.into_inner());
    if current.is_some() {
        return Err(AlreadyInUse);
    }
    let t: &'static Table = Box::leak(Box::new(Table::leak(rows)));
    all.push(t);
    *current = Some(t);
    Ok(())
}

/// Makes `rows` the table from now on, while WEEP runs (a pack enabled,
/// disabled, installed or removed), and returns its [`generation`]. The
/// table before stays in memory: rows handed out from it stay valid.
pub fn replace(rows: Rows) -> u64 {
    let t: &'static Table = Box::leak(Box::new(Table::leak(rows)));
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let mut current = CURRENT.write().unwrap_or_else(|e| e.into_inner());
    all.push(t);
    *current = Some(t);
    all.len() as u64 - 1
}

/// The current table's generation: 0 for the first table of the run, one
/// more for each [`replace`]. A holder of rows that reads this again and
/// finds it changed reads the rows again.
pub fn generation() -> u64 {
    table();
    (ALL.lock().unwrap_or_else(|e| e.into_inner()).len() as u64).saturating_sub(1)
}

/// The language with this id in the current table, else in the newest
/// earlier table that had it: for what holds a language the table has
/// since dropped (a document still open in a disabled pack's language,
/// until it is detected again).
pub fn language_ever(id: &str) -> Option<&'static Language> {
    if let Some(l) = crate::language(id) {
        return Some(l);
    }
    let all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    all.iter()
        .rev()
        .find_map(|t| t.languages.iter().find(|l| l.id == id))
}

/// [`language_ever`] by a test: the first language that `test` takes.
pub fn language_ever_by(test: impl Fn(&Language) -> bool) -> Option<&'static Language> {
    if let Some(l) = crate::LANGUAGES.iter().find(|l| test(l)) {
        return Some(l);
    }
    let all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    all.iter()
        .rev()
        .find_map(|t| t.languages.iter().find(|l| test(l)))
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
