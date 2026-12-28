//! Syntax highlighting: tree-sitter grammars and their standard capture
//! names, mapped onto the keys of Fleet's `textAttributes` table so a theme
//! colours WEEP's editor the way it colours Fleet's.
//!
//! `Highlighter::highlight` parses and highlights a whole text (a diff's
//! side, a preview's code block); an editor's document highlights only
//! the rows it shows, from the tree it keeps (`Highlighter::highlight_tree`).

use std::ops::Range;
use std::path::Path;
use std::sync::OnceLock;
use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter as TsHighlighter};

mod cc;
mod cctests;
pub mod complete;
mod docker;
mod dotnet;
mod dotnetrelations;
mod dotnettests;
pub mod dotnettypes;
mod entry;
mod go;
mod gotests;
pub mod grammars;
mod highlight;
mod http;
pub mod indent;
mod jvm;
mod jvm_tests;
pub mod layers;
mod markdown;
/// A Markdown code span's key (WEEP's own, `docs/weep-ids.md`).
pub const MARKDOWN_CODE_SPAN: &str = markdown::CODE_SPAN;
mod markup;
pub mod nodes; // a tree's nodes kept without its parser (Helix mode's tree keys)
pub mod obsolete;
pub mod outline;
mod python;
pub mod relations;
mod script;
pub mod source;
mod sql;
pub mod structure;
pub mod symbols;
pub mod testcalls;
// The web pack's step 7: the components' queries, each its framework lane's file.
mod astro;
mod shell;
mod svelte;
mod vue;
pub mod yaml;
pub use complete::{complete_statement, StatementEdit};
pub use grammars::{GrammarError, PackGrammar};
pub use layers::Layer;
pub use source::Source;
pub use structure::{enclosing_heads, Fold, SyntaxProblem, SyntaxTree};
pub use symbols::{
    crumb_at, symbol_chain, Badge, BadgeColor, BadgeShape, Crumb, Shows, Symbol, SymbolKind,
};
pub use tree_sitter::{InputEdit, Point, Tree};

/// The languages WEEP ships grammars for, and a pack's grammar
/// ([`Language::Pack`], loaded as Wasm by [`grammars`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Rust,
    C,
    Cpp,
    Json,
    Toml,
    Markdown,
    /// JavaScript, with JSX.
    JavaScript,
    TypeScript,
    /// TypeScript with JSX.
    Tsx,
    /// SQL, one grammar for PostgreSQL's, SQLite's and DuckDB's scripts.
    Sql,
    /// The web pack's markup (`docs/web/markup.md`). HTML is the first
    /// grammar with embedded languages ([`layers`]).
    Html,
    Css,
    Scss,
    Less,
    /// The web pack's step 7 (`docs/web/frameworks.md`): the components,
    /// hosts of HTML's nodes with script and style layers.
    Vue,
    Svelte,
    Astro,
    /// jig's command files (`jigfile`, `*.jig`).
    Jig,
    /// The Python pack (`docs/roadmap.md`, "A language pack").
    Python,
    /// The C# and F# pack (`docs/csharp.md`): C#, F#'s source files and
    /// scripts, and F#'s signature files (`.fsi`), which the F# row's
    /// grammar has a twin for ([`Language::from_path`]).
    CSharp,
    FSharp,
    FSharpSignature,
    /// Razor and Blazor (`.razor`, `.cshtml`, decision 10): C# with HTML's
    /// elements as a layer.
    Razor,
    /// The Go pack (`docs/go.md`): Go, and its module files `go.mod`,
    /// `go.sum` and `go.work`, each a grammar of its own.
    Go,
    GoMod,
    GoSum,
    GoWork,
    /// The Java and Kotlin pack (`docs/java.md`): Java, Kotlin (`.kt` and
    /// the `.kts` scripts, one grammar for both rows), Groovy for Gradle's
    /// `build.gradle`, and `.properties` files.
    Java,
    Kotlin,
    Groovy,
    Properties,
    /// The HTTP client's request files (`.http`, `.rest`; `docs/http.md`), on
    /// WEEP's own grammar: a host, its bodies and scripts layers ([`layers`]).
    Http,
    /// The YAML pack (`docs/yaml.md`). A row of another pack may name the
    /// grammar too (`grammar = "yaml"`, the Compose files'): its files get
    /// the same colours, symbols, folds and Enter.
    Yaml,
    /// Dockerfiles (the Docker pack, `docs/docker.md`).
    Dockerfile,
    /// The shell pack (`docs/shell.md`): Bash and the shells it reads as
    /// itself (`sh`, `dash`, `ksh`).
    Bash,
    /// The shell pack's fish.
    Fish,
    /// The shell pack's PowerShell.
    PowerShell,
    /// Markdown's inline grammar (tree-sitter-md's second): emphasis, links,
    /// code spans and inline HTML inside a paragraph or a heading. Never a
    /// file's own grammar: a layer of a Markdown file per `inline` node
    /// (`crate::markdown`), the Markdown row's (its comments, its name).
    MarkdownInline,
    /// A grammar a pack brought (`docs/plugins.md`, step 2): colours and
    /// folds from its queries, the rest of what is written per grammar
    /// (symbols, completion's rules, relations) left out.
    Pack(PackGrammar),
}

/// How many grammars WEEP ships ([`Language::all`]).
pub(crate) const LANGUAGES: usize = 38;

impl Language {
    /// The grammar a file is parsed with: its language's in the language
    /// table (`weep_lang`), when WEEP ships that grammar.
    pub fn from_path(path: &Path) -> Option<Language> {
        Language::from_grammar(weep_lang::of_path(path)?.grammar?).map(|l| l.twin_for(path))
    }

    /// The grammar of a file on disk as a document opens it: C and C++'s
    /// `.h` by its folder's sources (`weep_lang::of_file`), every other
    /// file as [`Language::from_path`].
    pub fn from_file(path: &Path) -> Option<Language> {
        Language::from_grammar(weep_lang::of_file(path)?.grammar?).map(|l| l.twin_for(path))
    }

    /// The grammar a file of this grammar's row is parsed with: F#'s
    /// signature files (`.fsi`) with the F# grammar's signature twin, which
    /// reads `val` declarations and type signatures the source grammar does
    /// not; every other file with its row's grammar.
    fn twin_for(self, path: &Path) -> Language {
        let signature = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("fsi"));
        match self {
            Language::FSharp if signature => Language::FSharpSignature,
            other => other,
        }
    }

    /// The grammar the language table calls `name`: a bundled one, else a
    /// pack's that [`grammars::register`] took and a row of the table names.
    pub fn from_grammar(name: &str) -> Option<Language> {
        Language::all()
            .into_iter()
            .find(|l| l.grammar() == name)
            .or_else(|| {
                let pack = grammars::find(name)?;
                weep_lang::LANGUAGES
                    .iter()
                    .any(|r| r.grammar == Some(name))
                    .then_some(Language::Pack(pack))
            })
    }

    /// Whether this is a pack's grammar (Wasm), not one WEEP ships.
    pub fn is_pack(self) -> bool {
        matches!(self, Language::Pack(_))
    }

    /// The table's name for this grammar, which is also the id of the
    /// language it is named after.
    pub fn grammar(self) -> &'static str {
        match self {
            Language::Rust => "rust",
            Language::C => "c",
            Language::Cpp => "cpp",
            Language::Json => "json",
            Language::Toml => "toml",
            Language::Markdown => "markdown",
            Language::JavaScript => "javascript",
            Language::TypeScript => "typescript",
            Language::Tsx => "tsx",
            Language::Sql => "sql",
            Language::Html => "html",
            Language::Css => "css",
            Language::Scss => "scss",
            Language::Less => "less",
            Language::Vue => "vue",
            Language::Svelte => "svelte",
            Language::Astro => "astro",
            Language::Jig => "jig",
            Language::Python => "python",
            Language::CSharp => "csharp",
            Language::FSharp => "fsharp",
            Language::FSharpSignature => "fsharp_signature",
            Language::Razor => "razor",
            Language::Go => "go",
            Language::GoMod => "gomod",
            Language::GoSum => "gosum",
            Language::GoWork => "gowork",
            Language::Java => "java",
            Language::Kotlin => "kotlin",
            Language::Groovy => "groovy",
            Language::Properties => "properties",
            Language::Http => "http",
            Language::Yaml => "yaml",
            Language::Dockerfile => "dockerfile",
            Language::Bash => "bash",
            Language::Fish => "fish",
            Language::PowerShell => "powershell",
            Language::MarkdownInline => "markdown_inline",
            Language::Pack(grammar) => grammar.name(),
        }
    }

    /// Its place in [`Language::all`]; a pack's grammar has none.
    pub(crate) fn slot(self) -> usize {
        Language::all()
            .iter()
            .position(|l| *l == self)
            .expect("every grammar is in the list")
    }

    /// The row of the language this grammar is named after (`tsx` is the
    /// grammar of `typescriptreact`).
    fn row_id(self) -> &'static str {
        match self {
            Language::Tsx => "typescriptreact",
            Language::FSharpSignature => "fsharp",
            Language::MarkdownInline => "markdown",
            // The Go pack: VS Code's ids for the module files.
            Language::GoMod => "go.mod",
            Language::GoSum => "go.sum",
            Language::GoWork => "go.work",
            // The Java and Kotlin pack: the id vscode-java gives the files.
            Language::Properties => "java-properties",
            // The shell pack: VS Code's id for the scripts Bash's grammar reads.
            Language::Bash => "shellscript",
            other => other.grammar(),
        }
    }

    /// The table's row of the language this grammar is named after; for a
    /// pack's grammar, the first row that names it ([`Language::from_grammar`]
    /// gives one only when a row does). The table may have been made again
    /// since this grammar was given to a file (a pack disabled while WEEP
    /// runs): then the row of an earlier table, until the file's language
    /// is detected again (`weep_lang::language_ever`).
    pub fn row(self) -> &'static weep_lang::Language {
        if let Language::Pack(grammar) = self {
            let name = grammar.name();
            return weep_lang::language_ever_by(|r| r.grammar == Some(name))
                .expect("a row names the pack's grammar");
        }
        weep_lang::language_ever(self.row_id()).expect("a row for every grammar")
    }

    /// The name the status bar shows, Fleet's spelling.
    pub fn display_name(self) -> &'static str {
        self.row().name
    }

    /// The line-comment prefix `toggle_line_comment` uses.
    pub fn line_comment(self) -> Option<&'static str> {
        self.row().line_comment
    }

    /// The block-comment delimiters, for a block-comment toggle.
    pub fn block_comment(self) -> Option<(&'static str, &'static str)> {
        self.row().block_comment
    }

    /// Whether typing an opening bracket or quote inserts its closer.
    pub fn auto_pairs(self) -> bool {
        self.row().auto_pairs
    }

    /// Whether the grammar's syntax errors are problems. SQL's grammar
    /// is one for every dialect and parses much valid SQL of each with
    /// errors (SQLite's `PRAGMA` and `BEGIN … END` triggers, DuckDB's
    /// `FROM`-first selects and `COPY … (FORMAT parquet)`, PostgreSQL's
    /// `ON CONFLICT … DO UPDATE` and PL/pgSQL bodies; the tests' corpus
    /// counts them), so an error underline there would more often be
    /// wrong than right: the database says what is wrong when the
    /// statement runs.
    ///
    /// The web pack's markup grammars report none either. A browser reads
    /// any HTML, and the grammar marks what browsers take (a `<` in text,
    /// an attribute without its quote closed); the style sheet grammars
    /// lag the languages (the tests' corpus counts what each misreads).
    /// Their servers say what is wrong, and a `<script>`'s JavaScript,
    /// a layer of its own grammar, still reports its own.
    ///
    /// Nor do the components' (the web pack's step 7): their markup is
    /// HTML's, read by grammars that lag their languages; their servers
    /// say what is wrong, and a script's layer reports its own.
    ///
    /// C and C++ are parsed without preprocessing, so macros and even
    /// valid conditional declarations can look like errors. The language
    /// server diagnoses them with the compilation settings.
    ///
    /// jig's grammar is for colours and folds, looser than jig's parser
    /// and not checked against each release of the language; `jig --lsp`
    /// says what is wrong, in jig's own words.
    ///
    /// Python's are problems: its grammar follows the language closely
    /// (`tests/python.rs` parses real-looking code of every construct,
    /// `match`, `type` and the f-strings of 3.12 among them, without one),
    /// and a file is the program, with no preprocessor or build settings
    /// that a tree could not see.
    ///
    /// C#'s are problems: its grammar parsed 160 files of a real project
    /// (some 14,000 lines, top-level programs, records, patterns, raw and
    /// interpolated strings among them) without one, and a branch of `#if`
    /// the grammar does not take is one node, not an error. F#'s are not:
    /// its grammar (0.3, "unstable" by its own name) misread 4 of 82 files of
    /// two real projects (some 21,000 lines that compile), a `#nowarn`
    /// between a union's cases among them (`tests/dotnet.rs`); FsAutoComplete
    /// says what is wrong, at rung 1.
    ///
    /// Go's are problems: its grammar is tree-sitter's own, kept with the
    /// language (generics, `for range` over a function, labels and
    /// struct tags parse clean in `tests/go.rs`), and Go has no
    /// preprocessor (a build constraint is a comment). The module files'
    /// are not: their grammars lag the `go` command (`go.mod`'s has no
    /// `godebug`, `go.work`'s no `toolchain`), and gopls says what is
    /// wrong in a `go.mod`.
    ///
    /// Java's, Kotlin's and Groovy's are not: Java's grammar lags the
    /// language (Java 25's `import module java.base;` reads as an error),
    /// Kotlin's and Groovy's are younger still, and the servers say what
    /// is wrong (`docs/java.md`, "Rung 0: text").
    ///
    /// A request file's are not: its grammar is WEEP's own, for colours,
    /// folds and the list of requests, and reads a request still being
    /// typed; what is wrong with a request is said when it is sent. Its
    /// bodies' layers say none either (`{{variables}}` in JSON), its
    /// scripts' JavaScript does.
    ///
    /// YAML's are: of 2,567 files of other projects that are no Helm
    /// template it has an error in four, all of them broken
    /// (`docs/yaml.md`). A template's are left out (`yaml::is_template`).
    ///
    /// The shells' are not: Bash's grammar misreads valid lines (a second
    /// `$x` before `=~` in `[[ ]]`), fish's some of its own, and
    /// PowerShell's fails on 5.9 % of 3,066 files of other projects
    /// (`docs/shell.md`, "The grammars"); ShellCheck says what is wrong
    /// in a Bash script.
    ///
    /// A Dockerfile's are not: BuildKit's frontends add to the language
    /// (`# syntax=`), and Docker says what is wrong when it builds.
    ///
    /// A pack's grammar says it in its row (`syntax_errors = false`).
    pub fn reports_syntax_errors(self) -> bool {
        if let Language::Pack(grammar) = self {
            let name = grammar.name();
            return weep_lang::language_ever_by(|r| r.grammar == Some(name))
                .is_none_or(|r| r.syntax_errors);
        }
        !matches!(
            self,
            Language::Sql
                | Language::C
                | Language::Cpp
                | Language::Html
                | Language::Css
                | Language::Scss
                | Language::Less
                | Language::Vue
                | Language::Svelte
                | Language::Astro
                | Language::Jig
                | Language::FSharp
                | Language::FSharpSignature
                | Language::Razor
                | Language::GoMod
                | Language::GoSum
                | Language::GoWork
                | Language::Java
                | Language::Kotlin
                | Language::Groovy
                | Language::Properties
                | Language::Http
                | Language::Dockerfile
                | Language::Bash
                | Language::Fish
                | Language::PowerShell
        )
    }

    /// The shell pack's three.
    pub(crate) fn is_shell(self) -> bool {
        matches!(self, Language::Bash | Language::Fish | Language::PowerShell)
    }

    pub fn all() -> [Language; LANGUAGES] {
        [
            Language::Rust,
            Language::C,
            Language::Cpp,
            Language::Json,
            Language::Toml,
            Language::Markdown,
            Language::JavaScript,
            Language::TypeScript,
            Language::Tsx,
            Language::Sql,
            Language::Html,
            Language::Css,
            Language::Scss,
            Language::Less,
            Language::Vue,
            Language::Svelte,
            Language::Astro,
            Language::Jig,
            Language::Python,
            Language::CSharp,
            Language::FSharp,
            Language::FSharpSignature,
            Language::Razor,
            Language::Go,
            Language::GoMod,
            Language::GoSum,
            Language::GoWork,
            Language::Java,
            Language::Kotlin,
            Language::Groovy,
            Language::Properties,
            Language::Http,
            Language::Yaml,
            Language::Dockerfile,
            Language::Bash,
            Language::Fish,
            Language::PowerShell,
            Language::MarkdownInline,
        ]
    }
}

/// Tree-sitter's conventional capture names, in the order the highlighter
/// is configured with, paired with the Fleet attribute key each paints as.
/// `configure` matches a capture to the longest of these that prefixes it,
/// so `function.method.call` lands on `function.method`.
pub(crate) const CAPTURES: &[(&str, &str)] = &[
    ("attribute", "metadata"),
    ("boolean", "boolean"),
    ("comment", "comment"),
    ("comment.documentation", "comment.doc"),
    ("constant", "identifier.constant"),
    ("constant.builtin", "boolean"),
    ("constructor", "identifier.type"),
    ("embedded", "identifier"),
    ("escape", "string.escape"),
    ("function", "identifier.function.call"),
    ("function.builtin", "identifier.function.call"),
    // A function's name where it is declared: `CC_HIGHLIGHTS`' own capture.
    ("function.declaration", "identifier.function.declaration"),
    ("function.macro", "identifier.function.call"),
    ("function.method", "identifier.function.call"),
    ("keyword", "keyword"),
    ("label", "identifier.constant"),
    ("number", "number"),
    ("operator", "punctuation.operator"),
    ("property", "identifier.field"),
    ("punctuation", "punctuation"),
    ("punctuation.bracket", "punctuation"),
    ("punctuation.delimiter", "punctuation"),
    ("punctuation.special", "punctuation"),
    ("string", "string"),
    ("string.special", "string"),
    ("string.special.key", "key.json"),
    ("tag", "tagName.html"),
    ("type", "identifier.type"),
    ("type.builtin", "identifier.type"),
    ("variable", "identifier.variable"),
    ("variable.builtin", "identifier.this"),
    ("variable.parameter", "identifier.parameter"),
    ("text.title", "markup.heading"),
    ("text.literal", "markup.code.block"),
    ("text.reference", "link"),
    ("text.uri", "link"),
    ("text.emphasis", "markup.italic"),
    ("text.strong", "markup.bold"),
    // The web pack: Fleet's keys for HTML and for CSS, which its theme
    // files name (`tools/fleet-probe/out/theme-text-attributes.txt`). The
    // capture names are WEEP's own, written by `markup`'s queries.
    ("attribute.html", "attributeName.html"),
    ("string.html", "attributeValue.html"),
    ("html.bracket", "tag.html"),
    ("html.tag.custom", "tagName.custom.html"),
    ("html.entity", "entityReference.html"),
    ("css.selector", "selector.css"),
    ("css.selector.tag", "selector.tag.css"),
    ("css.selector.class", "selector.class.css"),
    ("css.selector.id", "selector.id.css"),
    ("css.selector.pseudo", "selector.pseudo.css"),
    ("css.attribute", "attributeName.css"),
    ("css.property", "propertyName.css"),
    ("css.value", "propertyValue.css"),
    ("css.keyword", "keyword.css"),
    ("css.keyword.important", "keyword.important.css"),
    ("css.number", "number.css"),
    ("css.number.unit", "number.unit.css"),
    ("css.hex", "hex.css"),
    ("css.string", "string.css"),
    ("css.function", "identifier.function.css"),
    ("css.mixin", "mixin.css"),
    ("css.variable", "identifier.variable.css"),
    ("css.punctuation", "punctuation.css"),
    // The Python pack: a format string's `{` and `}` (an f-string's), the
    // colour Fleet paints them (`docs/fleet-probe.md`, "Python: the colours
    // of a file").
    ("string.format", "string.formatItem"),
    // The C# and F# pack (`docs/fleet-probe.md`, "C# and F#: the colours of
    // a file"): a struct's or an enum's name where C# declares it, in the
    // colour Fleet paints it (its theme's `identifier.typeParameter`), and
    // an F# static member's name where it is declared (Fleet's
    // `identifier.method.static`, the colour of a call, in italics).
    ("type.value", "identifier.typeParameter"),
    ("function.static", "identifier.method.static"),
    // The Go pack (`docs/fleet-probe.md`, "Go: the colours of a file"): a
    // struct field's tag, Fleet's own Go key (the text's colour).
    ("go.tag", go::TAG_KEY),
    // The Java and Kotlin pack (`docs/fleet-probe.md`, "Java and Kotlin:
    // the colours of a file"): an enum's constant where it is declared, in
    // the italics Fleet paints it (its theme's `identifier.field.static`).
    ("constant.enum", "identifier.field.static"),
    // Markdown (`markdown`): WEEP's own capture names, on the keys Fleet
    // paints a Markdown editor with (`docs/fleet-probe.md`, "Markdown's
    // source: colours and folds"); a link's and its parts' keys are several at once.
    ("markdown.heading", "markup.heading"),
    ("markdown.mark", markdown::MARK),
    ("markdown.info", "markup.heading"),
    ("markdown.code", "markup.code.block"),
    ("markdown.quote", "markup.code.block"),
    ("markdown.plain", "punctuation"),
    ("markdown.link", markdown::LINK),
    ("markdown.title", "string"),
    ("markdown.escape", "string.escape"),
    ("markdown.entity", "entityReference.html"),
    ("markdown.italic", "markup.italic"),
    ("markdown.bold", "markup.bold"),
    ("markdown.strike", markdown::STRIKE),
    // The YAML pack: Fleet's own YAML keys (`docs/fleet-probe.md`, "YAML:
    // the colours of a file").
    ("yaml.key", "key.yaml"),
    ("yaml.value", "value.yaml"),
    ("yaml.anchor", "identifier.anchor.yaml"),
    ("yaml.alias", "identifier.alias.yaml"),
    ("yaml.merge", "punctuation.operator.merge.yaml"),
    ("yaml.tag", "schema.yaml"),
];

/// A highlighted byte range and the Fleet attribute key it paints as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub attribute: &'static str,
}

pub struct Highlighter {
    inner: TsHighlighter,
    /// Whether `inner`'s parser holds a Wasm store, which a pack's grammar
    /// parses in ([`grammars`]); given back when the highlighter goes.
    store: bool,
}

impl Drop for Highlighter {
    fn drop(&mut self) {
        if self.store {
            grammars::give_back(self.inner.parser());
        }
    }
}

impl Default for Highlighter {
    fn default() -> Self {
        Highlighter::new()
    }
}

/// A grammar's highlighting, compiled: tree-sitter-highlight's
/// configuration and what [`highlight::highlight_tree`] needs beside it.
pub(crate) type Compiled = (HighlightConfiguration, highlight::TreeQuery);

/// `language`'s highlighting, compiled the first time it is asked for and
/// kept for the process: compiling a grammar's queries takes milliseconds
/// to tens of them (all eight took some 200 ms together, which every
/// [`Highlighter::new`], so every document opened or previewed, once paid).
/// None when the grammar's queries do not compile.
fn compiled(language: Language) -> Option<&'static Compiled> {
    if let Language::Pack(grammar) = language {
        // Compiled when the pack's grammar was loaded.
        return Some(grammar.compiled());
    }
    static SLOTS: [OnceLock<Option<Compiled>>; LANGUAGES] = [const { OnceLock::new() }; LANGUAGES];
    SLOTS[language.slot()]
        .get_or_init(|| compile(language))
        .as_ref()
}

/// Compiles `language`'s highlighting now, if nothing has yet: for a thread
/// other than the one that draws (a document's first parse), so the first
/// rows painted do not wait for it.
pub fn warm(language: Language) {
    compiled(language);
    // A host's injection query with it; an embedded language's queries
    // are compiled when a layer of it is first parsed (`layers::parse`).
    layers::warm(language);
}

fn compile(language: Language) -> Option<Compiled> {
    // The web languages (M11). The last matching pattern wins, so what
    // is more particular comes later: JSX's tags over JavaScript's
    // names, TypeScript's types over both.
    let typescript = || {
        format!(
            "{}\n{}\n{}",
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            TYPESCRIPT_PARAMETERS,
            tree_sitter_typescript::HIGHLIGHTS_QUERY
        )
    };
    let config = match language {
        Language::Rust => HighlightConfiguration::new(
            tree_sitter_rust::LANGUAGE.into(),
            "rust",
            tree_sitter_rust::HIGHLIGHTS_QUERY,
            injections(language),
            "",
        ),
        Language::C => HighlightConfiguration::new(
            tree_sitter_c::LANGUAGE.into(),
            "c",
            &format!(
                "{}\n{}\n{}",
                tree_sitter_c::HIGHLIGHT_QUERY,
                CC_HIGHLIGHTS,
                C_HIGHLIGHTS
            ),
            "",
            "",
        ),
        Language::Cpp => HighlightConfiguration::new(
            tree_sitter_cpp::LANGUAGE.into(),
            "cpp",
            &format!(
                "{}\n{}\n{}\n{}",
                tree_sitter_c::HIGHLIGHT_QUERY,
                tree_sitter_cpp::HIGHLIGHT_QUERY,
                CC_HIGHLIGHTS,
                CPP_HIGHLIGHTS
            ),
            "",
            "",
        ),
        Language::Json => HighlightConfiguration::new(
            tree_sitter_json::LANGUAGE.into(),
            "json",
            // tree-sitter-highlight lets the last matching pattern win, and
            // the grammar's `(string) @string` comes after its key pattern;
            // restating the key pattern last gives object keys their own colour.
            &format!(
                "{}\n(pair key: (_) @string.special.key)",
                tree_sitter_json::HIGHLIGHTS_QUERY
            ),
            "",
            "",
        ),
        Language::Toml => HighlightConfiguration::new(
            tree_sitter_toml_ng::LANGUAGE.into(),
            "toml",
            tree_sitter_toml_ng::HIGHLIGHTS_QUERY,
            "",
            "",
        ),
        Language::Markdown => HighlightConfiguration::new(
            tree_sitter_md::LANGUAGE.into(),
            "markdown",
            markdown::BLOCK_HIGHLIGHTS,
            injections(language),
            "",
        ),
        Language::MarkdownInline => HighlightConfiguration::new(
            tree_sitter_md::INLINE_LANGUAGE.into(),
            "markdown_inline",
            markdown::INLINE_HIGHLIGHTS,
            injections(language),
            "",
        ),
        Language::JavaScript => HighlightConfiguration::new(
            tree_sitter_javascript::LANGUAGE.into(),
            "javascript",
            &format!(
                "{}\n{}\n{}",
                tree_sitter_javascript::HIGHLIGHT_QUERY,
                SCRIPT_PARAMETERS,
                tree_sitter_javascript::JSX_HIGHLIGHT_QUERY
            ),
            injections(language),
            "",
        ),
        Language::TypeScript => HighlightConfiguration::new(
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            "typescript",
            &typescript(),
            injections(language),
            "",
        ),
        Language::Tsx => HighlightConfiguration::new(
            tree_sitter_typescript::LANGUAGE_TSX.into(),
            "tsx",
            &format!(
                "{}\n{}",
                typescript(),
                tree_sitter_javascript::JSX_HIGHLIGHT_QUERY
            ),
            injections(language),
            "",
        ),
        Language::Sql => HighlightConfiguration::new(
            tree_sitter_sequel::LANGUAGE.into(),
            "sql",
            &sql_highlights(),
            "",
            "",
        ),
        Language::Html => HighlightConfiguration::new(
            tree_sitter_html::LANGUAGE.into(),
            "html",
            markup::HTML_HIGHLIGHTS,
            injections(language),
            "",
        ),
        Language::Css => HighlightConfiguration::new(
            tree_sitter_css::LANGUAGE.into(),
            "css",
            &markup::css_highlights(),
            "",
            "",
        ),
        Language::Scss => HighlightConfiguration::new(
            tree_sitter_scss::language(),
            "scss",
            &markup::scss_highlights(),
            "",
            "",
        ),
        Language::Less => HighlightConfiguration::new(
            tree_sitter_less::language(),
            "less",
            &markup::less_highlights(),
            "",
            "",
        ),
        // The web pack's step 7: each component's queries are its lane's
        // file's.
        Language::Vue => HighlightConfiguration::new(
            tree_sitter_vue_next::LANGUAGE.into(),
            "vue",
            &vue::highlights(),
            injections(language),
            "",
        ),
        Language::Svelte => HighlightConfiguration::new(
            tree_sitter_svelte_ng::LANGUAGE.into(),
            "svelte",
            &svelte::highlights(),
            injections(language),
            "",
        ),
        Language::Astro => HighlightConfiguration::new(
            tree_sitter_astro_next::LANGUAGE.into(),
            "astro",
            &astro::highlights(),
            injections(language),
            "",
        ),
        Language::Jig => HighlightConfiguration::new(
            tree_sitter_jig::LANGUAGE.into(),
            "jig",
            tree_sitter_jig::HIGHLIGHTS_QUERY,
            "",
            "",
        ),
        Language::Python => HighlightConfiguration::new(
            tree_sitter_python::LANGUAGE.into(),
            "python",
            &format!(
                "{}\n{}",
                tree_sitter_python::HIGHLIGHTS_QUERY,
                python::HIGHLIGHTS
            ),
            "",
            "",
        ),
        Language::CSharp => HighlightConfiguration::new(
            tree_sitter_c_sharp::LANGUAGE.into(),
            "csharp",
            dotnet::CSHARP_HIGHLIGHTS,
            "",
            "",
        ),
        Language::FSharp => HighlightConfiguration::new(
            tree_sitter_fsharp::LANGUAGE_FSHARP.into(),
            "fsharp",
            &dotnet::fsharp_highlights(),
            "",
            "",
        ),
        Language::FSharpSignature => HighlightConfiguration::new(
            tree_sitter_fsharp::LANGUAGE_SIGNATURE.into(),
            "fsharp_signature",
            &dotnet::fsharp_signature_highlights(),
            "",
            "",
        ),
        Language::Razor => HighlightConfiguration::new(
            tree_sitter_razor_modern::LANGUAGE.into(),
            "razor",
            &dotnet::razor_highlights(),
            injections(language),
            "",
        ),
        Language::Go => HighlightConfiguration::new(
            tree_sitter_go::LANGUAGE.into(),
            "go",
            go::go_highlights(),
            "",
            "",
        ),
        Language::GoMod => HighlightConfiguration::new(
            tree_sitter_go_modules::LANGUAGE_GOMOD.into(),
            "gomod",
            go::GOMOD_HIGHLIGHTS,
            "",
            "",
        ),
        Language::GoSum => HighlightConfiguration::new(
            tree_sitter_go_modules::LANGUAGE_GOSUM.into(),
            "gosum",
            go::GOSUM_HIGHLIGHTS,
            "",
            "",
        ),
        Language::GoWork => HighlightConfiguration::new(
            tree_sitter_go_modules::LANGUAGE_GOWORK.into(),
            "gowork",
            go::GOWORK_HIGHLIGHTS,
            "",
            "",
        ),
        Language::Java => HighlightConfiguration::new(
            tree_sitter_java::LANGUAGE.into(),
            "java",
            jvm::JAVA_HIGHLIGHTS,
            "",
            "",
        ),
        Language::Kotlin => HighlightConfiguration::new(
            tree_sitter_kotlin_ng::LANGUAGE.into(),
            "kotlin",
            jvm::KOTLIN_HIGHLIGHTS,
            "",
            "",
        ),
        Language::Groovy => HighlightConfiguration::new(
            tree_sitter_groovy::LANGUAGE.into(),
            "groovy",
            jvm::GROOVY_HIGHLIGHTS,
            "",
            "",
        ),
        Language::Properties => HighlightConfiguration::new(
            tree_sitter_properties::LANGUAGE.into(),
            "properties",
            jvm::PROPERTIES_HIGHLIGHTS,
            "",
            "",
        ),
        Language::Dockerfile => HighlightConfiguration::new(
            tree_sitter_containerfile::LANGUAGE.into(),
            "dockerfile",
            crate::docker::HIGHLIGHTS,
            "",
            "",
        ),
        Language::Http => HighlightConfiguration::new(
            tree_sitter_http_request::LANGUAGE.into(),
            "http",
            tree_sitter_http_request::HIGHLIGHTS_QUERY,
            injections(language),
            "",
        ),
        Language::Bash => HighlightConfiguration::new(
            tree_sitter_bash::LANGUAGE.into(),
            "bash",
            shell::BASH,
            "",
            "",
        ),
        Language::Fish => HighlightConfiguration::new(
            tree_sitter_fish::LANGUAGE.into(),
            "fish",
            shell::FISH,
            "",
            "",
        ),
        Language::PowerShell => HighlightConfiguration::new(
            tree_sitter_pwsh::LANGUAGE.into(),
            "powershell",
            shell::POWERSHELL,
            "",
            "",
        ),
        Language::Yaml => HighlightConfiguration::new(
            tree_sitter_yaml::LANGUAGE.into(),
            "yaml",
            yaml::HIGHLIGHTS,
            "",
            "",
        ),
        Language::Pack(_) => return None,
    };
    match config {
        Ok(config) => Some(configure(config, injections(language))),
        Err(e) => {
            eprintln!("weep-syntax: {language:?} grammar failed to load: {e}");
            None
        }
    }
}

/// `config` given [`CAPTURES`]' names, with what the tree's highlighter
/// needs beside it (`injections` is the query's head before its highlight
/// patterns).
pub(crate) fn configure(mut config: HighlightConfiguration, injections: &str) -> Compiled {
    let names: Vec<&str> = CAPTURES.iter().map(|(n, _)| *n).collect();
    config.configure(&names);
    let query = highlight::TreeQuery::new(&config, injections, &names);
    (config, query)
}

impl Highlighter {
    /// Costs nothing: a grammar's queries are compiled when a text of its
    /// language is first highlighted, once for every highlighter.
    pub fn new() -> Self {
        Highlighter {
            inner: TsHighlighter::new(),
            store: false,
        }
    }

    pub fn supports(&self, language: Language) -> bool {
        compiled(language).is_some()
    }

    /// Highlights `source` in full. Nested captures resolve to the innermost.
    /// A grammar with embedded languages ([`layers`]) is parsed into its
    /// layers and painted from them, as an editor's document is.
    pub fn highlight(&mut self, language: Language, source: &[u8]) -> Vec<Span> {
        // Go's too: its spans inside a node are laid from the tree.
        // The shells' as well.
        if !layers::embeds(language).is_empty() || language == Language::Go || language.is_shell() {
            let text = String::from_utf8_lossy(source);
            return match SyntaxTree::parse(language, &text) {
                Some(tree) => self.highlight_tree(&tree, &*text, 0..text.len()),
                None => Vec::new(),
            };
        }
        self.highlight_reference(language, source)
    }

    /// tree-sitter-highlight's own walk over `source`, with a parse of its
    /// own: what [`Highlighter::highlight`] is for a grammar without
    /// embedded languages, and the tests' reference for one with them
    /// (tree-sitter-highlight follows the same injection query, and opens
    /// a layer per pattern where WEEP lets the last pattern win: the same
    /// spans wherever one pattern alone names a range's language).
    #[doc(hidden)]
    pub fn highlight_reference(&mut self, language: Language, source: &[u8]) -> Vec<Span> {
        let Some((config, _)) = compiled(language) else {
            return Vec::new();
        };
        if language.is_pack() && !self.store {
            self.store = grammars::lend(self.inner.parser());
        }
        let host = !layers::embeds(language).is_empty();
        let injected = |name: &str| {
            let embedded = Language::from_injection(name).filter(|_| host)?;
            compiled(embedded).map(|(config, _)| config)
        };
        let Ok(events) = self.inner.highlight(config, source, None, None, injected) else {
            return Vec::new();
        };
        let mut spans = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        for event in events.flatten() {
            match event {
                HighlightEvent::HighlightStart(h) => stack.push(h.0),
                HighlightEvent::HighlightEnd => {
                    stack.pop();
                }
                HighlightEvent::Source { start, end } => {
                    if let Some((_, attribute)) = stack.last().and_then(|h| CAPTURES.get(*h)) {
                        spans.push(Span {
                            range: start..end,
                            attribute,
                        });
                    }
                }
            }
        }
        spans
    }

    /// The spans of `tree` (of `source`) over the bytes `range`, cut to it:
    /// what [`Highlighter::highlight`] gives for that text, without parsing.
    pub fn highlight_tree<S: Source + ?Sized>(
        &self,
        tree: &SyntaxTree,
        source: &S,
        range: Range<usize>,
    ) -> Vec<Span> {
        let spans = self.highlight_tree_by_query(tree, source, range.clone());
        // The Go pack: what Fleet paints inside one node of the grammar's
        // (a build constraint's word, a struct tag's value), which no
        // query can name.
        if tree.language() == Language::Go {
            return highlight::overlay(spans, go::marks(tree.tree(), source, range));
        }
        let language = tree.language();
        if language.is_shell() {
            return highlight::overlay(spans, shell::marks(language, tree.tree(), source, range));
        }
        spans
    }

    /// [`Highlighter::highlight_tree`] by the queries alone, without the
    /// spans laid inside a node afterwards: what tree-sitter-highlight's
    /// own walk gives ([`Highlighter::highlight_reference`]), for the tests
    /// that hold the two alike.
    #[doc(hidden)]
    pub fn highlight_tree_by_query<S: Source + ?Sized>(
        &self,
        tree: &SyntaxTree,
        source: &S,
        range: Range<usize>,
    ) -> Vec<Span> {
        let mut spans = match compiled(tree.language()) {
            Some((config, query)) => {
                highlight::highlight_tree(config, query, tree.tree(), source, range.clone())
            }
            None => Vec::new(),
        };
        // An embedded language's spans over the host's, a layer's layer
        // over its own.
        let markdown = tree.language() == Language::Markdown;
        for layer in tree.layers() {
            let Some((config, query)) = compiled(layer.language()) else {
                continue;
            };
            for part in layer.ranges() {
                let part = part.start.max(range.start)..part.end.min(range.end);
                if part.start >= part.end {
                    continue;
                }
                if layer.language() == Language::MarkdownInline {
                    // A paragraph's inlines nest in the block round them (a
                    // heading's bold text): their keys joined.
                    let over = markdown::inline_spans(layer.tree(), source, part);
                    spans = markdown::merge(spans, over);
                    continue;
                }
                let over =
                    highlight::highlight_tree(config, query, layer.tree(), source, part.clone());
                if markdown {
                    // A fence's code and an HTML block are their own
                    // grammar's colours, their plain text the editor's.
                    spans = markdown::cut(spans, std::slice::from_ref(&part));
                }
                spans = highlight::overlay(spans, over);
            }
        }
        spans
    }
}

/// The injection patterns each grammar's highlighting is made with (ahead
/// of its highlight patterns in one query).
fn injections(language: Language) -> &'static str {
    match language {
        Language::Rust => tree_sitter_rust::INJECTIONS_QUERY,
        Language::JavaScript | Language::TypeScript | Language::Tsx => {
            tree_sitter_javascript::INJECTIONS_QUERY
        }
        // The injections WEEP follows into layers (`layers::embeds`).
        Language::Html
        | Language::Vue
        | Language::Svelte
        | Language::Astro
        | Language::Razor
        | Language::Markdown
        | Language::MarkdownInline
        | Language::Http => layers::embeds(language),
        Language::Json
        | Language::Dockerfile
        | Language::C
        | Language::Cpp
        | Language::Toml
        | Language::Sql
        | Language::Css
        | Language::Scss
        | Language::Less
        | Language::Jig
        | Language::Python
        | Language::CSharp
        | Language::FSharp
        | Language::FSharpSignature
        | Language::Go
        | Language::GoMod
        | Language::GoSum
        | Language::GoWork
        | Language::Java
        | Language::Kotlin
        | Language::Groovy
        | Language::Properties
        | Language::Yaml
        | Language::Bash
        | Language::Fish
        | Language::PowerShell
        | Language::Pack(_) => "",
    }
}

/// SQL's highlight query: the grammar's own, its capture names (Neovim's)
/// renamed onto those [`CAPTURES`] knows, and WEEP's patterns after it,
/// which win on the nodes they share. Every word of the language is a
/// keyword: a clause's (`SELECT`), an operator's (`AND`, `IN`), a
/// modifier's (`DESC`, `UNIQUE`, `TEMP`), `CASE`'s; a built-in type
/// (`integer`, `text`) is a type, as a table's name is; `NULL` is a
/// constant beside `TRUE` and `FALSE`; a column is a field, an alias a
/// variable, `$1`, `?` and `:name` parameters.
fn sql_highlights() -> String {
    let mut query = tree_sitter_sequel::HIGHLIGHTS_QUERY.replace(" @spell", "");
    for (theirs, ours) in [
        ("@type.qualifier", "@keyword"),
        ("@keyword.operator", "@keyword"),
        ("@attribute", "@keyword"),
        ("@storageclass", "@keyword"),
        ("@conditional", "@keyword"),
        ("@field", "@property"),
        ("@parameter", "@variable.parameter"),
        ("@float", "@number"),
    ] {
        query = query.replace(theirs, ours);
    }
    query.push_str(SQL_HIGHLIGHTS);
    query
}

const SQL_HIGHLIGHTS: &str = r#"
(keyword_null) @constant.builtin
(column_definition name: (identifier) @property)
(index_fields (field column: (identifier) @property))
(create_index column: (identifier) @type)
(function_argument (identifier) @variable.parameter)
(dollar_quote) @string
"#;

/// C's and C++'s colours as Fleet 1.48 paints them, laid after the grammars'
/// stock queries (`docs/fleet-probe.md`, "C and C++: the colours of a
/// file"), in patterns both grammars compile. The last pattern on a node
/// wins, so a kind of name is first put back to what every name is and
/// then given what its place makes it. `@plain` is a capture the table has
/// no key for: the token keeps the text's colour, as Fleet shows it.
///
/// - A name is a name whatever its case: an upper-case one (a macro where
///   it is used, the stock query's `@constant`) and `NULL` are not painted
///   apart. An enumerator is a constant where it is declared.
/// - The preprocessor's own words are `metadata`; a macro's name where it
///   is defined is a plain name, a function-like one too, and a value
///   that is one number is a number.
/// - A field is `identifier.field` where it is read (and in a designated
///   initialiser), a plain name where it is declared or initialised.
/// - A call's name is a call's; a function's name where it is declared is
///   `identifier.function.declaration`.
/// - A label is a plain name. `true`, `false`, `nullptr` and the words the
///   stock query leaves out are keywords (seen in Fleet: `goto`, `true`,
///   `nullptr`; the others taken to be painted as every keyword is).
const CC_HIGHLIGHTS: &str = r##"
(identifier) @variable
(null) @plain
(null "nullptr" @keyword)
(true) @keyword
(false) @keyword
(enumerator name: (identifier) @constant)

[
 "#define"
 "#elif"
 "#elifdef"
 "#elifndef"
 "#else"
 "#endif"
 "#if"
 "#ifdef"
 "#ifndef"
 "#include"
 (preproc_directive)
] @attribute
((preproc_def value: (preproc_arg) @number)
 (#match? @number "^(0[xX][0-9a-fA-F']+|[0-9][0-9']*\\.?[0-9']*([eE][-+]?[0-9]+)?)[uUlLfF]*\\s*$"))

(field_identifier) @plain
(field_expression field: (field_identifier) @property)
(field_designator (field_identifier) @property)
(statement_identifier) @plain

(call_expression
  function: (identifier) @function)
(call_expression
  function: (field_expression
    field: (field_identifier) @function))
(function_declarator
  declarator: (identifier) @function.declaration)
(function_declarator
  declarator: (field_identifier) @function.declaration)

[
 "_Alignas"
 "_Alignof"
 "_Atomic"
 "_Generic"
 "_Noreturn"
 "alignas"
 "alignof"
 "asm"
 "constexpr"
 "goto"
 "noreturn"
 "register"
 "restrict"
 "thread_local"
] @keyword
"##;

/// What only C's grammar has: `auto` as a word of its own (a node in C++'s,
/// which its stock query paints as a type).
const C_HIGHLIGHTS: &str = r##"
"auto" @keyword
"##;

/// The same for what only C++'s grammar has, after `CC_HIGHLIGHTS`:
///
/// - C++'s calls and declared names again (a qualified name's last part,
///   a template's name), which `CC_HIGHLIGHTS` put back to plain names.
/// - A namespace's name is a type's, whatever its case (the stock query
///   paints only a capitalised one); a class's name before `::` is one.
/// - A constructor's name, a function declared with no type, and a
///   destructor's with its `~` are the type's name.
/// - `operator` and the four casts are keywords.
///
/// A template's parameter where it is used stays a type: Fleet leaves it
/// the text's colour, and the tree alone does not tell it from a type.
const CPP_HIGHLIGHTS: &str = r##"
(call_expression
  function: (qualified_identifier
    name: (identifier) @function))
(call_expression
  function: (qualified_identifier
    name: (qualified_identifier
      name: (identifier) @function)))
(template_function
  name: (identifier) @function)
(template_method
  name: (field_identifier) @function)

(function_declarator
  declarator: (qualified_identifier
    name: (identifier) @function.declaration))
(function_declarator
  declarator: (qualified_identifier
    name: (qualified_identifier
      name: (identifier) @function.declaration)))
(function_declarator
  declarator: (template_function
    name: (identifier) @function.declaration))

(namespace_identifier) @type

(function_definition
  !type
  declarator: (function_declarator
    declarator: [
      (identifier) @type
      (qualified_identifier name: (identifier) @type)
      (qualified_identifier
        name: (qualified_identifier name: (identifier) @type))
    ]))
(declaration
  !type
  declarator: (function_declarator
    declarator: [
      (identifier) @type
      (qualified_identifier name: (identifier) @type)
    ]))
(destructor_name) @type
(destructor_name (identifier) @type)

[
 "decltype"
 "operator"
 "static_assert"
] @keyword
((identifier) @keyword
 (#match? @keyword "^(static_cast|dynamic_cast|const_cast|reinterpret_cast)$"))
"##;

/// A function's parameters, which the grammars' own highlight queries leave
/// as plain names (JavaScript's ships them as a separate file, written for
/// its own grammar).
const SCRIPT_PARAMETERS: &str = "
(formal_parameters (identifier) @variable.parameter)
(formal_parameters (assignment_pattern left: (identifier) @variable.parameter))
(formal_parameters (rest_pattern (identifier) @variable.parameter))
(arrow_function parameter: (identifier) @variable.parameter)
";

/// The same for TypeScript's grammars, where a parameter is a node of its own.
const TYPESCRIPT_PARAMETERS: &str = "
(required_parameter pattern: (identifier) @variable.parameter)
(optional_parameter pattern: (identifier) @variable.parameter)
(required_parameter pattern: (rest_pattern (identifier) @variable.parameter))
(arrow_function parameter: (identifier) @variable.parameter)
";

#[cfg(test)]
mod tests {
    use super::*;

    fn attrs_for(lang: Language, src: &str, needle: &str) -> Vec<&'static str> {
        let mut h = Highlighter::new();
        let spans = h.highlight(lang, src.as_bytes());
        let at = src.find(needle).unwrap();
        spans
            .iter()
            .filter(|s| s.range.start <= at && at < s.range.end)
            .map(|s| s.attribute)
            .collect()
    }

    /// A grammar's queries are compiled once a process, not once a
    /// highlighter (every document has one): each of the eight compiles,
    /// and every highlighter is handed the same compiled queries.
    #[test]
    fn a_grammars_highlighting_is_compiled_once_for_every_highlighter() {
        for language in Language::all() {
            let first = compiled(language).expect("the grammar's queries compile");
            assert!(std::ptr::eq(first, compiled(language).unwrap()));
            assert!(Highlighter::new().supports(language));
        }
        let src = b"fn main() {}";
        assert_eq!(
            Highlighter::new().highlight(Language::Rust, src),
            Highlighter::new().highlight(Language::Rust, src)
        );
    }

    #[test]
    fn rust_keywords_strings_and_calls() {
        let src = "fn main() { let s = \"hi\"; println!(\"{}\", s); } // done";
        assert_eq!(attrs_for(Language::Rust, src, "fn"), ["keyword"]);
        assert_eq!(attrs_for(Language::Rust, src, "\"hi\""), ["string"]);
        assert_eq!(
            attrs_for(Language::Rust, src, "main"),
            ["identifier.function.call"]
        );
        assert_eq!(attrs_for(Language::Rust, src, "// done"), ["comment"]);
    }

    #[test]
    fn json_keys_and_values() {
        let src = r#"{ "name": "weep", "n": 3, "ok": true }"#;
        assert_eq!(attrs_for(Language::Json, src, "\"name\""), ["key.json"]);
        assert_eq!(attrs_for(Language::Json, src, "\"weep\""), ["string"]);
        assert_eq!(attrs_for(Language::Json, src, "3"), ["number"]);
        assert_eq!(attrs_for(Language::Json, src, "true"), ["boolean"]);
    }

    #[test]
    fn toml_and_markdown_load() {
        let mut h = Highlighter::new();
        assert!(!h
            .highlight(Language::Toml, b"[package]\nname = \"weep\"\n")
            .is_empty());
        assert!(!h
            .highlight(Language::Markdown, b"# Title\n\ntext\n")
            .is_empty());
    }

    #[test]
    fn the_web_languages_are_coloured_by_their_own_grammars() {
        let js = "function add(a, b) { return a + b; } // sum";
        assert_eq!(attrs_for(Language::JavaScript, js, "function"), ["keyword"]);
        assert_eq!(
            attrs_for(Language::JavaScript, js, "add"),
            ["identifier.function.call"]
        );
        assert_eq!(
            attrs_for(Language::JavaScript, js, "a,"),
            ["identifier.parameter"]
        );
        assert_eq!(attrs_for(Language::JavaScript, js, "// sum"), ["comment"]);
        let ts =
            "interface Point { x: number }\nconst p: Point = { x: 1 };\nfunction f(q: Point) {}";
        assert_eq!(
            attrs_for(Language::TypeScript, ts, "interface"),
            ["keyword"]
        );
        assert_eq!(
            attrs_for(Language::TypeScript, ts, "Point"),
            ["identifier.type"]
        );
        assert_eq!(
            attrs_for(Language::TypeScript, ts, "number"),
            ["identifier.type"]
        );
        assert_eq!(
            attrs_for(Language::TypeScript, ts, "q:"),
            ["identifier.parameter"]
        );
        let tsx = "const a = <div className=\"x\">{n as number}</div>;";
        assert_eq!(attrs_for(Language::Tsx, tsx, "div"), ["tagName.html"]);
        assert_eq!(attrs_for(Language::Tsx, tsx, "number"), ["identifier.type"]);
        assert_eq!(attrs_for(Language::Tsx, tsx, "\"x\""), ["string"]);
        // JSX is JavaScript's grammar too.
        assert_eq!(
            attrs_for(
                Language::JavaScript,
                tsx.replace(" as number", "").as_str(),
                "div"
            ),
            ["tagName.html"]
        );
    }

    #[test]
    fn sql_is_coloured_by_its_grammar() {
        let sql = "SELECT count(*) AS n, u.name, 'x' FROM s.users u WHERE u.id = $1 AND x IS NULL OR y > 2.5; -- end\n\
                   /* note */ CREATE TABLE t (id integer PRIMARY KEY, ok boolean DEFAULT true);\n\
                   CREATE FUNCTION add(a integer) RETURNS integer AS $$ SELECT a $$ LANGUAGE sql;\n\
                   SELECT CASE WHEN a THEN 1 END, b::text FROM t ORDER BY b DESC;";
        let at = |needle: &str| attrs_for(Language::Sql, sql, needle);
        for keyword in [
            "SELECT", "FROM", "WHERE", "AND", "IS", "CREATE", "PRIMARY", "DEFAULT", "CASE", "DESC",
            "LANGUAGE",
        ] {
            assert_eq!(at(keyword), ["keyword"], "{keyword}");
        }
        assert_eq!(at("count"), ["identifier.function.call"]);
        assert_eq!(at("users"), ["identifier.type"]);
        assert_eq!(at("name,"), ["identifier.field"]);
        assert_eq!(at("u WHERE"), ["identifier.variable"]);
        assert_eq!(at("$1"), ["identifier.parameter"]);
        assert_eq!(at("'x'"), ["string"]);
        assert_eq!(at("2.5"), ["number"]);
        assert_eq!(at("1 END"), ["number"]);
        assert_eq!(at("NULL"), ["boolean"]);
        assert_eq!(at("true"), ["boolean"]);
        assert_eq!(at("-- end"), ["comment"]);
        assert_eq!(at("/* note */"), ["comment"]);
        assert_eq!(at("id integer"), ["identifier.field"]);
        assert_eq!(at("integer PRIMARY"), ["identifier.type"]);
        assert_eq!(at("text FROM"), ["identifier.type"]);
        assert_eq!(at("a integer"), ["identifier.parameter"]);
        assert_eq!(at("$$ SELECT"), ["string"]);
        assert_eq!(at("> 2.5"), ["punctuation.operator"]);
        assert_eq!(at("(*)"), ["punctuation"]);
        // A `.sql` file is SQL, and its toggle writes `-- `.
        assert_eq!(
            Language::from_path(Path::new("db/schema.sql")),
            Some(Language::Sql)
        );
        assert_eq!(Language::from_path(Path::new("rows.csv")), None);
        assert_eq!(Language::Sql.display_name(), "SQL");
        assert_eq!(Language::Sql.line_comment(), Some("-- "));
        assert_eq!(Language::Sql.block_comment(), Some(("/*", "*/")));
        assert!(Language::Sql.auto_pairs());
    }

    #[test]
    fn a_web_file_is_parsed_with_the_grammar_of_its_extension() {
        let of = |p: &str| Language::from_path(Path::new(p));
        assert_eq!(of("a.ts"), Some(Language::TypeScript));
        assert_eq!(of("a.mts"), Some(Language::TypeScript));
        assert_eq!(of("a.tsx"), Some(Language::Tsx));
        assert_eq!(of("a.js"), Some(Language::JavaScript));
        assert_eq!(of("a.jsx"), Some(Language::JavaScript));
        assert_eq!(Language::Tsx.display_name(), "TypeScript React");
        assert_eq!(Language::JavaScript.line_comment(), Some("// "));
    }

    #[test]
    fn language_from_path() {
        assert_eq!(
            Language::from_path(Path::new("a/b.rs")),
            Some(Language::Rust)
        );
        assert_eq!(
            Language::from_path(Path::new("Cargo.toml")),
            Some(Language::Toml)
        );
        assert_eq!(Language::from_path(Path::new("x.txt")), None);
        assert_eq!(
            Language::from_path(Path::new("x.jsonc")),
            Some(Language::Json)
        );
    }

    #[test]
    fn a_signature_file_is_parsed_with_the_twin() {
        let of = |p: &str| Language::from_path(Path::new(p));
        assert_eq!(of("Shapes.fs"), Some(Language::FSharp));
        assert_eq!(of("script.fsx"), Some(Language::FSharp));
        assert_eq!(of("build.fsscript"), Some(Language::FSharp));
        assert_eq!(of("Shapes.fsi"), Some(Language::FSharpSignature));
        assert_eq!(of("SHAPES.FSI"), Some(Language::FSharpSignature));
        assert_eq!(of("Program.cs"), Some(Language::CSharp));
        assert_eq!(of("build.csx"), Some(Language::CSharp));
        assert_eq!(Language::FSharpSignature.display_name(), "F#");
        assert_eq!(
            Language::FSharpSignature.block_comment(),
            Some(("(*", "*)"))
        );
        assert_eq!(Language::CSharp.display_name(), "C#");
        assert_eq!(of("Index.razor"), Some(Language::Razor));
        assert_eq!(of("Home.cshtml"), Some(Language::Razor));
        // The project files are plain text at rung 0.
        for p in ["App.csproj", "App.sln", "App.fsproj"] {
            assert_eq!(of(p), None, "{p}");
        }
    }

    #[test]
    fn every_grammar_has_its_row_and_every_rows_grammar_is_shipped() {
        for l in Language::all() {
            // F#'s signature twin is the F# row's, chosen by `.fsi`
            // (`a_signature_file_is_parsed_with_the_twin`).
            if l == Language::FSharpSignature {
                assert_eq!(l.row().id, "fsharp");
                continue;
            }
            // Markdown's inline grammar is no file's: a layer of the
            // Markdown row's files.
            if l == Language::MarkdownInline {
                assert_eq!(l.row().id, "markdown");
                continue;
            }
            assert_eq!(l.row().grammar, Some(l.grammar()));
            // A row of whole file names (the Go pack's module files) by
            // its first; every other by its first extension.
            let path = match l.row().extensions.first() {
                Some(ext) => Path::new("x").with_extension(ext),
                None => Path::new(l.row().file_names[0]).to_path_buf(),
            };
            assert_eq!(Language::from_path(&path), Some(l));
            assert_eq!(Language::from_grammar(l.grammar()), Some(l));
        }
        for row in weep_lang::LANGUAGES {
            if let Some(grammar) = row.grammar {
                assert!(Language::from_grammar(grammar).is_some(), "{grammar}");
            }
        }
        assert_eq!(Language::Rust.line_comment(), Some("// "));
        assert_eq!(Language::Toml.line_comment(), Some("# "));
        assert_eq!(Language::Json.line_comment(), None);
        assert_eq!(Language::Markdown.block_comment(), Some(("<!--", "-->")));
        assert_eq!(Language::Json.display_name(), "JSON");
    }
}
