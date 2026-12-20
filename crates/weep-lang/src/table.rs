//! The rows still written in Rust, and the bundled table's order: Rust
//! first (the pack every common tool is tried on first), each bundled
//! pack where its rows stood before they moved into `packs/`
//! (`docs/plugins.md`, step 1), the web rows in the order their three
//! packs hold them ("The web rows").

use super::{Bundled, Install, Language, Part, Program, Roots, Server};

/// The bundled packs, their files compiled in.
pub static PACKS: &[Bundled] = &[
    Bundled {
        id: "c-cpp",
        manifest: include_str!("../../../packs/c-cpp/pack.toml"),
        languages: include_str!("../../../packs/c-cpp/languages.toml"),
    },
    Bundled {
        id: "jig",
        manifest: include_str!("../../../packs/jig/pack.toml"),
        languages: include_str!("../../../packs/jig/languages.toml"),
    },
    Bundled {
        id: "web",
        manifest: include_str!("../../../packs/web/pack.toml"),
        languages: include_str!("../../../packs/web/languages.toml"),
    },
    Bundled {
        id: "json",
        manifest: include_str!("../../../packs/json/pack.toml"),
        languages: include_str!("../../../packs/json/languages.toml"),
    },
    Bundled {
        id: "web-frameworks",
        manifest: include_str!("../../../packs/web-frameworks/pack.toml"),
        languages: include_str!("../../../packs/web-frameworks/languages.toml"),
    },
];

/// The bundled table, in its order: the table WEEP had before its rows
/// moved into packs, row for row, but for the web rows' order, which is
/// their packs' (`docs/plugins.md`, "The web rows").
pub static PARTS: &[Part] = &[
    Part::Rust {
        languages: FIRST,
        servers: &[RUST_ANALYZER],
        formatters: &[],
    },
    Part::Pack(&PACKS[0]),
    Part::Rust {
        languages: DATA,
        servers: &[],
        formatters: &[],
    },
    Part::Pack(&PACKS[1]),
    Part::Pack(&PACKS[2]),
    Part::Pack(&PACKS[3]),
    Part::Rust {
        languages: REST,
        servers: &[],
        formatters: &[],
    },
    Part::Pack(&PACKS[4]),
];

/// What a row has when it has nothing above rung 0.
const TEXT: Language = Language {
    id: "",
    name: "",
    extensions: &[],
    file_names: &[],
    grammar: None,
    line_comment: None,
    block_comment: None,
    auto_pairs: true,
    servers: &[],
    toolchain: None,
    checker: None,
    adapter: None,
    test_runners: &[],
    build_tool: None,
    manifests: &[],
    run_types: &[],
};

/// Rust's row.
static FIRST: &[Language] = &[Language {
    id: "rust",
    name: "Rust",
    extensions: &["rs"],
    grammar: Some("rust"),
    line_comment: Some("// "),
    block_comment: Some(("/*", "*/")),
    servers: &["rust-analyzer"],
    toolchain: Some("rust"),
    checker: Some("flycheck"),
    adapter: Some("lldb-dap"),
    test_runners: &[("cargo", "libtest")],
    build_tool: Some("cargo"),
    manifests: &["Cargo.toml"],
    run_types: &["cargo"],
    ..TEXT
}];

/// TOML.
static DATA: &[Language] = &[Language {
    id: "toml",
    name: "TOML",
    extensions: &["toml"],
    grammar: Some("toml"),
    line_comment: Some("# "),
    ..TEXT
}];

/// Markdown and the databases pack's.
static REST: &[Language] = &[
    Language {
        id: "markdown",
        name: "Markdown",
        extensions: &["md", "markdown"],
        grammar: Some("markdown"),
        block_comment: Some(("<!--", "-->")),
        ..TEXT
    },
    // The databases pack's language (`docs/roadmap.md`): a script's
    // highlighting, folds and outline, for `.sql` files and the database
    // console. One grammar for every dialect; the console's connection,
    // not the file, says which database runs it. `.ddl` is a schema
    // script. No server, toolchain or adapter yet.
    Language {
        id: "sql",
        name: "SQL",
        extensions: &["sql", "ddl"],
        grammar: Some("sql"),
        line_comment: Some("-- "),
        block_comment: Some(("/*", "*/")),
        ..TEXT
    },
    // Tables as text: known by language so a result exported from the
    // database tools, or a file a query reads (DuckDB's `FROM 'x.csv'`), is
    // told from plain text. No grammar: the editor treats them as plain
    // text.
    Language {
        id: "csv",
        name: "CSV",
        extensions: &["csv"],
        ..TEXT
    },
    Language {
        id: "tsv",
        name: "TSV",
        extensions: &["tsv"],
        ..TEXT
    },
];

const RUST_ANALYZER: Server = Server {
    id: "rust-analyzer",
    name: "rust-analyzer",
    programs: &[Program::new("rust-analyzer", &[])],
    root_markers: &["Cargo.toml", "rust-project.json"],
    // One for the workspace: it finds the Cargo workspaces below the root
    // itself, and the linter, the Cargo tool and the toolchain choice are
    // the workspace's.
    roots: Roots::Workspace,
    // Fleet's own keys.
    settings: "rust-analyzer",
    section: "rust-analyzer",
    init_from_settings: true,
    toolchain: Some("rust"),
    rust_analyzer: true,
    install: Some(Install {
        line: "rustup component add rust-analyzer",
        into_folder: None,
    }),
    ..Server::BLANK
};
