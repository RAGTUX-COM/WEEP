//! A pack's grammars (`docs/plugins.md`, step 2): a tree-sitter grammar
//! built to WebAssembly (`tree-sitter build --wasm`, 0.27) and its queries,
//! read from a pack's `grammars/<name>/`, beside the grammars WEEP ships.
//!
//! The folder holds:
//!
//! - `<name>.wasm`, the grammar. It must export one `tree_sitter_<x>`
//!   function; `<x>` (the name in its `grammar.js`) may differ from the
//!   folder's name, which is the name the pack's rows use.
//! - `highlights.scm`, its colours, with tree-sitter's usual capture names
//!   ([`crate::CAPTURES`] maps them onto Fleet's keys, as it does for the
//!   bundled grammars). A capture it does not know paints nothing.
//! - `folds.scm`, optional: each `@fold` capture over several rows folds
//!   from the end of its first row, beside the folds every grammar gets
//!   from its bracket pairs.
//!
//! Nothing else is read: injections, locals, tags, indents
//! ([`UNREAD`]). The grammar is never a host of embedded languages and
//! never embedded.
//!
//! A pack's grammar is loaded ([`load`]) by compiling its Wasm on an engine
//! of its own (a plain `wasmtime::Engine`: tree-sitter's store traps on
//! one with epoch interruption, which the plugin host's budgets need) and
//! its queries against it, then registered ([`register`]) for the run:
//! leaked to `'static` as the language table's rows are, and named by
//! [`PackGrammar`], a small `Copy` handle that [`Language::Pack`] holds.
//!
//! A parser of a Wasm grammar needs a Wasm store (some 2 ms to make,
//! against microseconds for a parser), so a store is kept: a
//! [`SyntaxTree`](crate::SyntaxTree) and a [`Highlighter`](crate::Highlighter)
//! keep theirs while they live and give it back when dropped, and the next
//! parser takes it ([`parser`]).
//!
//! Without the `wasm-grammars` feature, [`load`] refuses every grammar.

use crate::structure::line_region_fold;
use crate::{Compiled, Fold, Language};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator, Tree};
use tree_sitter_highlight::HighlightConfiguration;

/// The highlight query's file.
pub const HIGHLIGHTS: &str = "highlights.scm";
/// The fold query's file (optional).
pub const FOLDS: &str = "folds.scm";
/// Query files a grammar's folder may hold that WEEP does not read.
pub const UNREAD: &[&str] = &[
    "injections.scm",
    "locals.scm",
    "tags.scm",
    "indents.scm",
    "textobjects.scm",
];

/// The grammar's file in its folder: `<name>.wasm`.
pub fn wasm_file(name: &str) -> String {
    format!("{name}.wasm")
}

/// Whether `name` may name a pack's grammar: ASCII letters, digits, `_`
/// and `-`.
pub fn is_grammar_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Whether this build loads pack grammars (the `wasm-grammars` feature).
pub const fn available() -> bool {
    cfg!(feature = "wasm-grammars")
}

/// A registered pack grammar ([`register`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PackGrammar(u16);

impl fmt::Debug for PackGrammar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PackGrammar({:?})", self.name())
    }
}

impl PackGrammar {
    fn get(self) -> &'static Loaded {
        TABLE.read().expect("grammar table")[self.0 as usize]
    }

    /// The name the rows use (its folder's).
    pub fn name(self) -> &'static str {
        // Leaked with the rest of the entry.
        let name: &'static str = &self.get().name;
        name
    }

    pub(crate) fn language(self) -> &'static tree_sitter::Language {
        &self.get().language
    }

    pub(crate) fn compiled(self) -> &'static Compiled {
        &self.get().compiled
    }

    /// The `@fold` captures of `tree` over several rows (`folds.scm`).
    pub(crate) fn folds(self, tree: &Tree, text: &str) -> Vec<Fold> {
        let Some(query) = &self.get().folds else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut cursor = QueryCursor::new();
        let mut captures = cursor.captures(query, tree.root_node(), text.as_bytes());
        while let Some((m, i)) = captures.next() {
            let node = m.captures()[*i].node;
            out.extend(line_region_fold(node, text));
        }
        out
    }
}

/// A pack's grammar, compiled with its queries, not yet registered.
pub struct Loaded {
    name: String,
    language: tree_sitter::Language,
    compiled: Compiled,
    folds: Option<Query>,
    /// Capture names of `highlights.scm` that map onto no Fleet key.
    unmapped: Vec<String>,
    /// Its files as they were when it was loaded ([`is_current`]).
    stamp: Stamp,
    /// The store the module was loaded in, kept with it.
    #[cfg(feature = "wasm-grammars")]
    _store: tree_sitter::WasmStore,
}

/// A grammar folder and its files as they are on disk: each one's size
/// and time.
type Stamp = (PathBuf, Vec<Option<(u64, std::time::SystemTime)>>);

fn stamp(name: &str, folder: &Path) -> Stamp {
    let files = [wasm_file(name), HIGHLIGHTS.to_string(), FOLDS.to_string()]
        .iter()
        .map(|f| {
            let m = std::fs::metadata(folder.join(f)).ok()?;
            Some((m.len(), m.modified().ok()?))
        })
        .collect();
    (folder.to_path_buf(), files)
}

impl fmt::Debug for Loaded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Loaded")
            .field("name", &self.name)
            .field("folds", &self.folds.is_some())
            .finish()
    }
}

impl Loaded {
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The highlight captures that paint nothing: no Fleet key for them.
    pub fn unmapped_captures(&self) -> &[String] {
        &self.unmapped
    }

    /// Whether `folds.scm` was there.
    pub fn has_folds(&self) -> bool {
        self.folds.is_some()
    }
}

/// Why a grammar did not load: the file, the place in it when there is
/// one (1-based row and column), and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrammarError {
    pub file: PathBuf,
    pub position: Option<(usize, usize)>,
    pub message: String,
}

impl fmt::Display for GrammarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file.display())?;
        if let Some((row, column)) = self.position {
            write!(f, ":{row}:{column}")?;
        }
        write!(f, ": {}", self.message)
    }
}

impl std::error::Error for GrammarError {}

/// Loads the grammar `name` from `folder` (a pack's `grammars/<name>/`):
/// compiles its Wasm and its queries. Nothing is registered.
pub fn load(name: &str, folder: &Path) -> Result<Loaded, GrammarError> {
    let wasm_path = folder.join(wasm_file(name));
    let error = |file: &Path, message: String| GrammarError {
        file: file.to_path_buf(),
        position: None,
        message,
    };
    if !is_grammar_name(name) {
        return Err(error(
            folder,
            format!("`{name}` is not ASCII letters, digits, `_` and `-`"),
        ));
    }
    let read = |path: &Path| std::fs::read(path).map_err(|e| error(path, e.to_string()));
    let stamp = stamp(name, folder);
    let bytes = read(&wasm_path)?;
    let highlights_path = folder.join(HIGHLIGHTS);
    let highlights = String::from_utf8(read(&highlights_path)?)
        .map_err(|_| error(&highlights_path, "not UTF-8".to_string()))?;
    let folds_path = folder.join(FOLDS);
    let folds = match std::fs::read(&folds_path) {
        Ok(bytes) => Some(
            String::from_utf8(bytes).map_err(|_| error(&folds_path, "not UTF-8".to_string()))?,
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(error(&folds_path, e.to_string())),
    };
    let exported = exported_language(&bytes, name).map_err(|m| error(&wasm_path, m))?;
    let (language, store) = load_wasm(&exported, &bytes).map_err(|m| error(&wasm_path, m))?;
    let query_error = |file: &Path, e: tree_sitter::QueryError| GrammarError {
        file: file.to_path_buf(),
        position: Some((e.row + 1, e.column + 1)),
        message: query_message(&e),
    };
    let config = HighlightConfiguration::new(language.clone(), name, &highlights, "", "")
        .map_err(|e| query_error(&highlights_path, e))?;
    let compiled = crate::configure(config, "");
    let unmapped = unmapped(&compiled.0.query);
    let folds = match folds {
        Some(source) => {
            let query = Query::new(&language, &source).map_err(|e| query_error(&folds_path, e))?;
            if query.capture_index_for_name("fold").is_none() {
                return Err(error(&folds_path, "no `@fold` capture".to_string()));
            }
            Some(query)
        }
        None => None,
    };
    #[cfg(not(feature = "wasm-grammars"))]
    let () = store;
    Ok(Loaded {
        name: name.to_string(),
        language,
        compiled,
        folds,
        unmapped,
        stamp,
        #[cfg(feature = "wasm-grammars")]
        _store: store,
    })
}

/// A query error's words without tree-sitter's own "Query error at r:c."
/// (the place is said beside the file).
fn query_message(e: &tree_sitter::QueryError) -> String {
    use tree_sitter::QueryErrorKind as K;
    let what = match e.kind {
        K::Field => "no field ",
        K::NodeType => "no node type ",
        K::Capture => "no capture ",
        K::Predicate => "a bad predicate: ",
        K::Structure => "a pattern the grammar cannot match: ",
        // Its message is the line again with a caret under the place.
        K::Syntax => return "a syntax error".to_string(),
        K::Language => "",
    };
    let message = e.message.trim().replace('\n', " ");
    format!("{what}{message}")
}

/// The capture names of `query` that map onto no Fleet key, `_`-led ones
/// (a predicate's helpers) left out.
fn unmapped(query: &Query) -> Vec<String> {
    let names: Vec<&str> = crate::CAPTURES.iter().map(|(n, _)| *n).collect();
    query
        .capture_names()
        .iter()
        .filter(|c| !c.starts_with('_'))
        .filter(|c| {
            !names.iter().any(|n| {
                let parts: Vec<&str> = c.split('.').collect();
                n.split('.').all(|p| parts.contains(&p))
            })
        })
        .map(|c| c.to_string())
        .collect()
}

/// The `<x>` of the module's `tree_sitter_<x>` export: the one there is,
/// or, of several, the one named as the folder is.
fn exported_language(bytes: &[u8], name: &str) -> Result<String, String> {
    let bad = || "not a WebAssembly module".to_string();
    if bytes.get(..4) != Some(b"\0asm") || bytes.len() < 8 {
        return Err(bad());
    }
    fn uleb(b: &[u8], at: &mut usize) -> Option<usize> {
        let (mut value, mut shift) = (0usize, 0);
        loop {
            let byte = *b.get(*at)?;
            *at += 1;
            value |= ((byte & 0x7f) as usize) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
            shift += 7;
            if shift > 35 {
                return None;
            }
        }
    }
    let mut found: Vec<String> = Vec::new();
    let mut at = 8;
    while at < bytes.len() {
        let id = bytes[at];
        at += 1;
        let size = uleb(bytes, &mut at).ok_or_else(bad)?;
        let end = at
            .checked_add(size)
            .filter(|e| *e <= bytes.len())
            .ok_or_else(bad)?;
        if id == 7 {
            // The export section: name, kind (0 a function), index.
            let mut p = at;
            let count = uleb(bytes, &mut p).ok_or_else(bad)?;
            for _ in 0..count {
                let len = uleb(bytes, &mut p).ok_or_else(bad)?;
                let export = bytes.get(p..p + len).ok_or_else(bad)?;
                p += len;
                let kind = *bytes.get(p).ok_or_else(bad)?;
                p += 1;
                uleb(bytes, &mut p).ok_or_else(bad)?;
                let export = std::str::from_utf8(export).unwrap_or("");
                if let Some(x) = export.strip_prefix("tree_sitter_") {
                    if kind == 0 && !x.contains("_external_scanner_") {
                        found.push(x.to_string());
                    }
                }
            }
        }
        at = end;
    }
    let own = name.replace('-', "_");
    match found.len() {
        0 => Err(
            "exports no `tree_sitter_<name>` function: not a grammar built with `tree-sitter build --wasm`"
                .to_string(),
        ),
        1 => Ok(found.remove(0)),
        _ if found.contains(&own) => Ok(own),
        _ => Err(format!(
            "exports several grammars ({}) and none is `tree_sitter_{own}`",
            found.join(", ")
        )),
    }
}

#[cfg(feature = "wasm-grammars")]
mod wasm {
    use std::sync::{Mutex, OnceLock};
    use tree_sitter::{Parser, WasmStore};

    /// The grammars' own engine: plain, no epoch interruption.
    fn engine() -> &'static wasmtime::Engine {
        static ENGINE: OnceLock<wasmtime::Engine> = OnceLock::new();
        ENGINE.get_or_init(wasmtime::Engine::default)
    }

    /// Stores given back, for the next parser.
    static SPARE: Mutex<Vec<WasmStore>> = Mutex::new(Vec::new());
    /// How many are kept; more are dropped.
    const KEPT: usize = 16;

    pub(super) fn store() -> Option<WasmStore> {
        if let Some(store) = SPARE.lock().ok()?.pop() {
            return Some(store);
        }
        WasmStore::new(engine()).ok()
    }

    pub(super) fn give_back(parser: &mut Parser) {
        if let Some(store) = parser.take_wasm_store() {
            if let Ok(mut spare) = SPARE.lock() {
                if spare.len() < KEPT {
                    spare.push(store);
                }
            }
        }
    }

    pub(super) fn load(
        name: &str,
        bytes: &[u8],
    ) -> Result<(tree_sitter::Language, WasmStore), String> {
        let mut store = WasmStore::new(engine()).map_err(|e| e.to_string())?;
        let language = store
            .load_language(name, bytes)
            .map_err(|e| e.message.trim().to_string())?;
        Ok((language, store))
    }
}

#[cfg(feature = "wasm-grammars")]
fn load_wasm(
    name: &str,
    bytes: &[u8],
) -> Result<(tree_sitter::Language, tree_sitter::WasmStore), String> {
    wasm::load(name, bytes)
}

#[cfg(not(feature = "wasm-grammars"))]
fn load_wasm(_: &str, _: &[u8]) -> Result<(tree_sitter::Language, ()), String> {
    Err("this build of WEEP loads no Wasm grammars (built without `wasm-grammars`)".to_string())
}

/// A parser set to `language`; for a pack's grammar with a Wasm store, a
/// kept one if there is one. None when the grammar is not in this build.
pub(crate) fn parser(language: Language) -> Option<Parser> {
    let mut parser = Parser::new();
    if language.is_pack() && !lend(&mut parser) {
        return None;
    }
    parser
        .set_language(&crate::structure::grammar(language)?)
        .ok()?;
    Some(parser)
}

/// Gives `parser` a Wasm store; whether it has one.
pub(crate) fn lend(parser: &mut Parser) -> bool {
    #[cfg(feature = "wasm-grammars")]
    if let Some(store) = wasm::store() {
        return parser.set_wasm_store(store).is_ok();
    }
    let _ = parser;
    false
}

/// Takes `parser`'s Wasm store back, for the next parser.
pub(crate) fn give_back(parser: &mut Parser) {
    #[cfg(feature = "wasm-grammars")]
    wasm::give_back(parser);
    let _ = parser;
}

/// The registered grammars, in order.
static TABLE: RwLock<Vec<&'static Loaded>> = RwLock::new(Vec::new());

/// Whether `name` is a bundled grammar's (SQL's too, in a build without
/// it) or a registered one's.
pub fn taken(name: &str) -> bool {
    Language::all().iter().any(|l| l.grammar() == name) || find(name).is_some()
}

/// The registered grammar called `name`: the newest of that name
/// ([`register_again`]).
pub fn find(name: &str) -> Option<PackGrammar> {
    let table = TABLE.read().ok()?;
    let index = table.iter().rposition(|l| l.name == name)?;
    Some(PackGrammar(index as u16))
}

/// Whether the grammar registered as `name` was loaded from `folder` as
/// its files are now (their sizes and times): a pack loaded again while
/// WEEP runs keeps it, with nothing compiled again.
pub fn is_current(name: &str, folder: &Path) -> bool {
    let Some(found) = find(name) else {
        return false;
    };
    let now = stamp(name, folder);
    now.1.first().is_some_and(Option::is_some) && found.get().stamp == now
}

/// Registers `loaded` for the run; [`Language::from_grammar`] finds it
/// from then on. Refused when its name is taken.
pub fn register(loaded: Loaded) -> Result<Language, String> {
    let mut table = TABLE.write().map_err(|_| "the grammar table is poisoned")?;
    if Language::all().iter().any(|l| l.grammar() == loaded.name) {
        return Err(format!(
            "the grammar `{}` is taken by a grammar WEEP has",
            loaded.name
        ));
    }
    if table.iter().any(|l| l.name == loaded.name) {
        return Err(format!(
            "the grammar `{}` is taken by another pack",
            loaded.name
        ));
    }
    let index = u16::try_from(table.len()).map_err(|_| "too many grammars")?;
    table.push(Box::leak(Box::new(loaded)));
    Ok(Language::Pack(PackGrammar(index)))
}

/// Registers `loaded` while WEEP runs (a pack installed, updated or
/// enabled again): as [`register`], but a pack's grammar of the same name
/// is replaced from now on ([`find`] gives the newest). The one before
/// stays in memory, so what holds it (a document's tree) still works; the
/// caller has checked that no other pack has the name.
pub fn register_again(loaded: Loaded) -> Result<Language, String> {
    let mut table = TABLE.write().map_err(|_| "the grammar table is poisoned")?;
    if Language::all().iter().any(|l| l.grammar() == loaded.name) {
        return Err(format!(
            "the grammar `{}` is taken by a grammar WEEP has",
            loaded.name
        ));
    }
    let index = u16::try_from(table.len()).map_err(|_| "too many grammars")?;
    table.push(Box::leak(Box::new(loaded)));
    Ok(Language::Pack(PackGrammar(index)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module with one export section, `exports` as functions.
    fn module(exports: &[&str]) -> Vec<u8> {
        let mut section = vec![exports.len() as u8];
        for (i, e) in exports.iter().enumerate() {
            section.push(e.len() as u8);
            section.extend(e.as_bytes());
            section.extend([0, i as u8]);
        }
        let mut out = b"\0asm\x01\0\0\0".to_vec();
        out.push(7);
        out.push(section.len() as u8);
        out.extend(section);
        out
    }

    #[test]
    fn the_grammar_is_the_modules_one_tree_sitter_export() {
        let one = module(&[
            "tree_sitter_json",
            "tree_sitter_json_external_scanner_create",
        ]);
        assert_eq!(exported_language(&one, "jsonw").unwrap(), "json");
        let two = module(&["tree_sitter_a", "tree_sitter_b_c"]);
        assert_eq!(exported_language(&two, "b-c").unwrap(), "b_c");
        assert!(exported_language(&two, "x")
            .unwrap_err()
            .contains("several grammars"));
        assert!(exported_language(&module(&["main"]), "x")
            .unwrap_err()
            .contains("exports no"));
        assert_eq!(
            exported_language(b"not wasm at all", "x").unwrap_err(),
            "not a WebAssembly module"
        );
        // A section longer than the file.
        assert!(exported_language(b"\0asm\x01\0\0\0\x07\x7f", "x").is_err());
    }

    #[test]
    fn a_bundled_name_is_taken() {
        assert!(taken("json") && taken("sql") && !taken("no-such-grammar"));
        assert!(is_grammar_name("json5") && is_grammar_name("my-lang"));
        assert!(!is_grammar_name("") && !is_grammar_name("a/b"));
    }
}
