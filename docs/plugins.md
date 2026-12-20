# Packs and plugins

Decided 2026-12-19 with the owner. Steps 1 (the format), 2 (a pack's grammar as Wasm) and 3
(the host, joined to the format and to the app for actions) are built; the rest is not yet.
Rule 8 of admission
(`docs/roadmap.md`) used to say "No plugin system. Packs are built in." It now says that the
packs are plugins, the built-in ones included, under the rules below. This document is the
plan and the record. Each step says what it builds and how it is checked, and keeps its
status current here.

## The decisions

1. **WEEP has plugins.** Rule 8 is changed (roadmap, "Rules of admission").
2. **The plugin host is on by default** in release builds, behind a cargo feature `plugins`
   (on in `weep`'s default features, off with `--no-default-features`), as scoria did. It adds
   about 14 MB (scoria's measurement: 13.7 MB for wasmtime with Cranelift and the component
   model, stripped).
3. **The built-in packs move onto the pack format.** Rust, the web pack, C and C++, jig, the
   databases' rows: each becomes a pack in the same format a third party writes, bundled in
   the binary. As JetBrains does, the IDE is a platform plus bundled packs, and that keeps the
   format complete. A pack that WEEP can only load because it is built in is a bug in the format.
4. **A plugin may start processes**, through a capability that names its programs. The user
   sees the list before enabling the plugin.

## What JetBrains does, and what WEEP takes

The probe of eight IDEs (`../jetbrains-probe/platform/reports/00-platform-diff.md`) found 306
bundled plugin ids and 3,154 extension points in use, 1,342 of them in all eight. An IDE is the
IntelliJ Platform plus bundled plugins. RustRover is the platform plus one customization
plugin. Fleet 1.48 is built the same way (88 plugins in `tools/fleet-probe/out/plugins.txt`,
`fleet.plugins.*` jars), with an `open-plugins` action and a marketplace behind it.

| IntelliJ Platform | WEEP |
| --- | --- |
| Bundled plugins make the IDE | Bundled packs make WEEP (decision 3) |
| `plugin.xml`: extensions registered as data into named extension points, code loaded lazily | `pack.toml`: rows into the slots WEEP already has (below); a component's code compiled only when one of its parts is first wanted |
| `depends`, required and optional, with a config file per optional dependency | A part's `when`: the languages present in the workspace (rule 4), or another pack enabled |
| `since-build` / `until-build` | The WIT world's version (`weep:pack@0.1.0`); the host keeps the worlds it has shipped and says why it refuses a newer one |
| Dynamic plugins: loaded and unloaded without a restart, under rules | Every pack: data is read again, a component instantiated again |
| The Plugin Verifier, against many IDE builds | `weep --check-pack <folder>`: the manifest, the rows, the queries against their grammar, the component against every world this WEEP speaks |
| Plugins run in the IDE's JVM with full trust | **Not taken.** A component runs in wasmtime with only the capabilities its manifest asks for and the user granted |
| The Marketplace: moderation, JetBrains' co-signature, paid plugins, accounts | **Not taken** (still under "never" in the roadmap). An index of SHA-256 pins at most (step 6) |
| A project's required plugins (`externalDependencies.xml`) | A workspace may *recommend* packs; only the user's own settings enable one |

## What scoria settled, and what WEEP takes from it

`../../11.11-scoria.cc/scoria/docs/scoria/Plugin SDK.md` compared the ways to run third-party
code and measured two routes in a spike (`tools/plugin-spike` there). WEEP takes its
conclusions without measuring again:

- **WIT components on wasmtime, not extism.** extism is 4.4 MB larger, its calls are 13 times
  slower (JSON both ways), it ties the host to its own wasmtime version, and it writes a disk
  cache under the home folder unless told not to.
- **Cranelift with `parallel-compilation`.** A component's compiled form is kept with
  `Component::serialize` in WEEP's cache folder, keyed by the wasmtime version, so a second
  start deserializes it (0.2 ms in the spike).
- **Guests for `wasm32-unknown-unknown`**, wrapped by `wasm-tools component new`. Then the
  component imports exactly the world's interfaces and no WASI.
- **Budgets by epoch.** A ticker advances the engine's epoch every 5 ms. A check has two
  ticks, everything else twenty unless its slot says otherwise. A call that runs over or
  traps is reported once, and the instance is started again.
- **A wasmtime long-term-support release, pinned exactly** and moved by itself, one LTS at a
  time, as the gpui pin is moved. Scoria's `crates/scoria-plugin` is on 48.
- **Changes applied when a call returns.** A failed command changes nothing. An open
  document is changed through its editor, as one undo step.

One thing WEEP does differently: scoria keeps its list of enabled plugins inside the vault,
so a synced vault brings its plugins with it. In WEEP a workspace never enables anything
(below), as rule 4 already has it for the network.

## The pack format

A pack is a folder:

```
<id>/pack.toml           the manifest: id, name, version, world, capabilities, parts
<id>/languages.toml      weep-lang rows: languages, servers, formatters
<id>/grammars/<name>/    a tree-sitter grammar as <name>.wasm, highlights.scm, folds.scm
<id>/snippets/           Fleet's snippets.json or VS Code's .code-snippets
<id>/themes/ keymaps/    Fleet's theme and keymap files, as WEEP loads them today
<id>/pack.wasm           the component, if the pack has code
<id>/data/               the pack's own data (the `data` capability)
```

- **The manifest.** `pack.toml` holds `id`, `name`, `version` (`major.minor.patch`), an
  optional `description`, for a pack with code `world` and `parts` (the world's exports it
  has: `actions`, `test-runner`, `build-tool`, `manifest-help`), and a `[capabilities]` table
  with the keys below (`processes` a list of program names). A key the format does not know
  refuses the pack, at the top level as in `[capabilities]`. `network = true` refuses it. A
  `world` without a `pack.wasm` or `parts`, a `pack.wasm` without a `world`, a world the host
  does not speak, and any code in a build without the `plugins` feature refuse it too.
- **The rows.** `languages.toml` holds `[[language]]`, `[[server]]` and `[[formatter]]`
  tables with `weep-lang`'s field names (`file_names`, `line_comment`, `root_markers`). A row
  leaves out what it does not set: rung 0's value for a language (`auto_pairs` on), and
  `Server::BLANK`'s for a server. A pair is a two-item array (`block_comment = ["/*", "*/"]`),
  a test runner is `{ run_type = "cargo", runner = "libtest" }`, and an enum is its variant's
  snake_case name (`roots = "marker"`) or a one-key table (`marker = { files = ["*.x"] }`,
  `tsdk = { arg = "--tsdk=" }`). A server's `defaults` and `init_options` stay JSON text in a
  string. A key the format does not know refuses the file. A test writes every row of the
  table in this form and reads it back equal (`toml_rows.rs`), so no row needs Rust.
- **Where packs live.** Bundled packs are compiled in. A user's packs are in `packs/<id>/`
  in WEEP's config folder. Nothing is read from a workspace's `.weep/` or `.fleet/` folder.
- **Enabled by the user alone.** `weep.packs.enabled` (a list of ids) is read from the user's
  own settings only (`USER_ONLY`, as `weep.vtsls.tsserver.globalPlugins`). A bundled pack is
  enabled unless listed in `weep.packs.disabled`. A workspace's `.weep/settings.json` may
  list `weep.packs.recommended`, which shows a notification once per workspace and enables
  nothing.
- **Ids.** A pack's id is ASCII letters, digits and `-`, and the name of its folder. Its
  actions are `<id>:<action>` (no Fleet id has a `:`; `tools/fleet-probe/out/actions.txt`, 385
  ids). Its settings are under `<id>.`, a prefix no Fleet key and no `weep.` key uses,
  checked when the pack loads. A pack that claims a taken id, action, language, run.json
  type, test runner or build tool is not loaded, and the notification says which and why.
  The bundled packs keep their ids and keys as they are today: Fleet's where Fleet has one,
  `weep.` and `weep/` for WEEP's own.
- **Quiet until needed** (rule 4) holds for every pack. Its rows show nothing until a file of
  their language is present. Its component is compiled and instantiated only when one of its
  parts is first wanted: a pack the workspace does not need costs a manifest's read and no more.

## The slots

These are the seams M11 and M12 already cut. A pack fills them, and adds no new kind of
surface.

| Slot | Today | In a pack |
| --- | --- | --- |
| Language, server, formatter rows | `weep-lang`'s tables in Rust | `languages.toml`, the same fields |
| Grammar | `weep-syntax`, compiled in | A `.wasm` grammar with its queries (step 2) |
| Snippets, themes, keymaps | Files in Fleet's formats | The same files in the pack's folder |
| Toolchain kind | `weep-toolchain::kinds()` | Discovery as data (folders, PATH, pin files); a probe through the component |
| Test runner | `weep-run`'s `testing::runner` seam: Plan, Reader, Dialect | The component's dialect: a runner's lines read into the neutral events |
| Build tool | `weep-cargo`'s `build::Project` | The component's project tree, read from the tool's metadata |
| Manifest help | `weep_crates::Helper` | The component's survey and completion |
| Debug adapter | `weep-dap`'s adapters by name | A row: program, arguments, the launch fields of a run.json type |
| run.json types | Fleet's types per row | Rows, the command each resolves to |
| Actions | The keymap's table | `<id>:<action>`, a check and a run, in Goto's action list and bindable |
| Code vision, gutter marks | `annotations.rs` | Entries handed back for a file's rows |
| Goto groups | `goto/kinds.rs` | Items in a group of the pack's own |
| Status bar items | The toolchain's and checker's slots | Text, a tooltip, an action on click |
| A tool in a panel | | A tree or a list as data, with Fleet's empty state (step 5) |
| A settings page | `settings_schema.rs` | A JSON schema, drawn as Fleet's Settings rows |

**A pack never paints.** Everything it shows is data that WEEP draws with pieces already
measured against Fleet, in both skins (rules 5, 6 and 7). Zed draws the same line. So a pack
cannot break Fleet's look, and the tui skin needs no work per pack.

## Capabilities

Each is off unless the manifest says `true`. A key the host does not know stops the pack from
loading. A user enables a pack in the Plugins page (step 4), seeing what it asks for. A new
version of a pack that asks for more is left disabled until the user enables it again.

| Capability | What it allows |
| --- | --- |
| `readDocument` | Read the document a call is about |
| `editDocument` | Edit it, through the editor, as one undo step |
| `readWorkspace` | Read any file under the workspace's roots, list them, read the language table's answers about them |
| `writeWorkspace` | Change files under the roots that exist; a change to a file open in an editor goes through that editor |
| `data` | Its own `data/` folder |
| `processes` | Start the programs the manifest names, through the toolchain's resolver (`weep-toolchain`'s `command`), with the arguments the component gives, in a process group killed whole on a timeout or when the workspace closes; their output comes back through `poll` |
| `network` | Never, for now. The rows' servers reach the network as they do today, under the `weep.` keys that already govern them |

`processes` names programs, never a shell. Bare names are found as WEEP finds a server
(the toolchain, the project's `node_modules/.bin`, WEEP's `servers/` folder, `PATH`). Listing
`sh`, `bash`, `cmd`, `powershell`, `node`, `python` or the like is allowed but shown in the
Plugins page as "may run any program". A program a pack lists that is not installed is said
once, as a missing server is now (`workspace/smart/install.rs`). A pack may carry an install
line, which runs only on the user's click (rule 4).

## Steps

Each step ends as a phase 2 milestone does (roadmap, "When a phase 2 milestone ends"), with
the quiet test run with every bundled pack enabled and with a third-party pack installed that
the fixture does not need.

1. **The format, data only.** `weep-pack` (no gpui): the manifest, the folder, rows read from
   TOML into `weep-lang`'s types, ids and namespaces checked, enabled and disabled lists, the
   `--check-pack` command. Move jig's rows first (one language, one optional server, no
   toolchain), then C and C++, as the proof that a pack needs no app code. Test: the table
   built from the files equals the table built from Rust, row by row, then delete the Rust.

   **Built** (2026-12-19, branch `lane/pack-format`):
   - `packs/jig/` and `packs/c-cpp/` at the repository's root, each a `pack.toml` and a
     `languages.toml`, compiled in with `include_str!`. Their rows were compared field by
     field with the Rust rows (`Language` and `Server` compare every field), then the Rust
     rows were deleted. The whole table, every row and field in order, came out the same
     before and after (checked once against the commit before the move). A test now reads
     the bundled packs and checks their key fields and their place in the table.
   - `weep-lang` reads `languages.toml` (`toml_rows.rs`, `parse_rows`) and holds the table a
     run uses (`registry.rs`). See "How the table is loaded" below.
   - `weep-pack` (no gpui): the manifest and its capabilities (`manifest.rs`), the folder
     (`layout`), a pack's rows checked against the table so far (`claims.rs`: a language id,
     extension, file name, server, formatter, run.json type, test runner or build tool
     already taken refuses the pack, and the reason names who has it; a language's servers
     and a formatter's server must exist; a grammar must be one WEEP has; a pack from
     outside keeps its settings keys under `<id>.`, and its id may not be `weep`, `fleet` or
     the first part of a key the bundled rows use). `Selection` reads `weep.packs.enabled`
     and `weep.packs.disabled` from the user's own settings; `recommended` reports a
     workspace's `weep.packs.recommended` and enables nothing. `load` puts the table
     together: the bundled packs not disabled, then each enabled pack from `packs/<id>/` in
     WEEP's config folder, in the list's order. `start` installs it.
   - `weep` calls `weep_pack::start` in `main` before anything reads the table, and prints a
     refused pack's reasons on standard error. `weep --check-pack <folder>` checks a folder
     as a user's pack against the bundled table (without the bundled pack of the same id),
     prints notes and errors, and exits 1 when it would not load.

   **How the table is loaded.** The lookups (`weep_lang::language`, `of_path`, `server`,
   `of_run_type`, `of_manifest`, `present`) read a process-wide table in a `OnceLock`.
   `weep_lang::install` sets it once at start. Without that call, the first read builds the
   bundled table with every bundled pack on, which is the table WEEP had before packs. So a
   library's tests, and any tool that never calls `install`, see the same rows as before. The
   rows are leaked to `'static` (`Vec::leak`, `Box::leak` for strings): the table is made
   once a run, and every lookup still hands out `&'static` rows. `LANGUAGES`, `SERVERS` and
   `FORMATTERS` became `Copy` handles (`Every<T>`) with `iter`, `Deref` to a slice and
   `IntoIterator`, so `for row in LANGUAGES` and `LANGUAGES.iter()` compile unchanged and no
   consumer was edited. The table keeps its order: the bundled table is a list of parts
   (`table.rs`, `PARTS`), Rust rows and packs, each pack where its rows stood.

   The brief was to keep `toml` and `serde` out of `weep-lang` if possible. It was not:
   the bundled rows must be there for every crate that reads the table without a call at
   start (`weep-syntax`'s `Language::row` expects a row for every grammar, `weep-lsp`'s
   tests ask for `clangd` and `jig`), and Rust has no code before `main`. The other ways
   were an `install` call in every test that reads a moved row (fragile, and silent when
   missed), or a build script that turns the TOML into Rust (a second reader to keep in
   step with the first). So `weep-lang` reads rows, with `toml` (no default features) and
   `serde`, and `weep-pack` does the rest: the manifest, ids, namespaces, enabling, the
   user's packs and the check.

   **Left:** the notification for a refused pack and for a workspace's recommendation
   (refusals go to standard error for now; the Plugins page, step 4); reading a pack's
   `snippets/`, `themes/` and `keymaps/` (`--check-pack` notes them as not read); a check
   of Fleet's own key prefixes against a pack's id (only the prefixes the bundled rows use
   are reserved; Fleet's list is in `tools/fleet-probe/out/`, which is not in the
   repository); whether a pack's toolchain, adapter, test runner, build tool or checker
   names something WEEP has code for (those crates are not `weep-pack`'s dependencies; an
   unknown name does nothing); the other bundled rows (Rust, the web pack, the databases',
   JSON, TOML, Markdown) moving onto the format. `c-cpp` keeps Fleet's
   `lsp.clangd.arguments`, which a pack from outside could not use, so `--check-pack
   packs/c-cpp` reports it; that is the namespace rule, not a gap in the format.
2. **Grammars as Wasm.** tree-sitter loads a grammar compiled to `.wasm` through its `wasm`
   feature. **Settled 2026-12-19 by a spike** (scratch only, no repository changed):
   - tree-sitter 0.25.10 (WEEP's) builds that feature on `wasmtime-c-api-impl` 29, a second
     wasmtime beside the host's: 5.5 MB more stripped, 42 more crates, and no shared engine.
     tree-sitter **0.27.x** builds it on wasmtime 48 (0.27.3, 2026-12-14: `^48.0.11`), the
     host's LTS, and cargo resolves the two to one `wasmtime` crate. Loading grammars then
     adds about 0.4 MB over the host. So: **move to tree-sitter 0.27, pin wasmtime
     `=48.0.12`, and move the two together.**
   - The port touches `weep-syntax` alone, in three places (`QueryMatch::captures()` is a
     method; `Highlighter::highlight` takes an encoding before the cancel flag; `Node::kind`
     is no longer `'static`). Every grammar crate WEEP uses accepts 0.27, and its tests gave
     the same results.
   - `WasmStore::new` takes the Rust `wasmtime::Engine`, but traps on an engine with
     `epoch_interruption`, which the host's budgets need. So grammars get an `Engine` of
     their own from the same crate. A runaway external scanner is stopped only by
     tree-sitter's progress callback, not by epochs.
   - Speed against the native grammar (medians, Threadripper 3995WX): a full parse
     1.6–2.5 times slower (JSON 4.1 MB: 326 against 513 ms; jig 0.5 MB: 14 against 35 ms), an
     incremental reparse after one edit the same (about 1.7 ms both), highlighting 1.35–1.75
     times slower. A new parser with a store costs 2.2 ms against 4 µs, so a Wasm language
     keeps its parsers and stores alive where WEEP makes a `Parser` per call today
     (`layers.rs`, `structure.rs`, `sql.rs`). tree-sitter-highlight works on a Wasm language,
     with the same spans.
   - The `wasm` feature builds wasmtime's C API through **cmake**, which every CI platform
     then needs. Packs build their grammar with the matching CLI (`tree-sitter build --wasm`,
     0.27.x).
   - Decision: **bundled grammars stay native; a pack's grammar loads as Wasm.**
     `weep_syntax::Language` is a closed enum with its highlight configurations fixed in code,
     so the step's real work is an open, data-driven grammar entry beside it.

   **Built** (2026-12-19, branch `lane/pack-grammars`):
   - tree-sitter and tree-sitter-highlight are 0.27.3 across the workspace, the spike's three
     edits in `weep-syntax`. Its tests give what they gave on 0.25 (with `sql`, the one test
     that failed before, `sql::corpus::broken_sql_has_errors_in_the_tree_but_no_problems`,
     still fails the same way). `wasmtime` is pinned `=48.0.12` in the workspace.
   - `weep-syntax`'s feature `wasm-grammars` turns on tree-sitter's `wasm`; `weep-pack`'s
     feature of the same name passes it on, and `weep`'s `plugins` feature (in its defaults)
     turns it on beside the host, both on one wasmtime crate. cmake is in `shell.nix`, in GitHub's Linux jobs
     (its macOS and Windows images have CMake) and checked on Forgejo's Windows machine and
     Mac, which must have it on `PATH`.
   - **A grammar's folder**, `grammars/<name>/` in a pack:
     - `<name>.wasm`, built with `tree-sitter build --wasm` (0.27.x). It must export one
       `tree_sitter_<x>` function; `<x>`, its `grammar.js` name, may differ from the
       folder's name, which is the name the pack's rows use (`grammar = "<name>"`).
     - `highlights.scm`, with tree-sitter's usual capture names, mapped onto Fleet's
       textAttributes keys by the table the bundled grammars use (`CAPTURES`). A capture
       with no key paints nothing; `--check-pack` lists them.
     - `folds.scm`, optional: each `@fold` capture over several rows folds from the end of
       its first row, as a TOML table does. Bracket pairs fold in every grammar already.
     - Nothing else is read: `injections.scm`, `locals.scm`, `tags.scm`, `indents.scm` are
       noted by `--check-pack`. A `LICENSE` or `README` beside them is left alone.
   - **The open entry.** `Language::Pack(PackGrammar)` is one more variant of the enum, so
     `Language` stays `Copy` and every caller compiles unchanged; `PackGrammar` is an index
     into `weep_syntax::grammars`' table. `grammars::load` compiles the Wasm on an `Engine`
     of its own (plain, no epoch interruption) and the queries against it, and reports a
     failure with the file and, for a query, its row and column. `grammars::register` adds
     it for the run (leaked to `'static`, as the rows are), refusing a name a bundled
     grammar or another pack has. `Language::from_grammar` finds it when a row names it.
     Highlighting (`Highlighter::highlight`, `highlight_tree`), parsing (`SyntaxTree`'s
     parse, fork, reparse), folds, brackets, selections, errors, comments and strings take
     either kind. A Wasm grammar needs a store per parser (2.2 ms to make), so a
     `SyntaxTree` and a `Highlighter` keep theirs and give it back when dropped; the next
     parser takes a kept one (up to 16 are kept).
   - **What degrades for a pack's grammar:** symbols (Goto symbol, the Symbols tool,
     breadcrumbs), `complete-statement`'s rules, relations' gutter marks
     and the test calls are code written per grammar, and give nothing. Its syntax errors are
     problems. It hosts no embedded language and is never embedded. A runaway external
     scanner is not stopped by a budget yet (tree-sitter's progress callback would).
   - `weep-pack`: a pack's `grammars/<name>/` folders are its grammars (`Pack::grammars`);
     its rows may name them. `load` compiles them (`load_grammars`) and refuses the pack when
     one fails or its name is a bundled grammar's or an earlier pack's; `start` registers
     them. `--check-pack` loads them the same way and prints what failed, `<file>:<row>:<col>:
     <what>`, and notes what is not read.
   - Tests: `crates/weep-pack/tests/packs/wasm-json/`, a pack for tests only with
     tree-sitter-json 0.24.8 built by the 0.27.3 CLI (its `README.md` says how). The Wasm
     grammar's tree, spans (both highlighters) and folds are the native JSON grammar's on a
     sample, an edit is parsed again from the old tree; a broken `.wasm`, a module without
     the grammar's function, broken highlight and fold queries and a missing file are refused
     with the file and place; a taken name is refused; the bundled grammars are unchanged.

   - Size: `weep`'s stripped release binary (Linux x64) went from 83,209,600 to 94,581,464
     bytes, 11.4 MB, which is wasmtime with Cranelift alone until the host shares it (then
     about 0.4 MB, the spike's measurement).

   **Left:** a progress callback to stop a runaway grammar; symbols from a `tags.scm`, which
   would give a pack's grammar an outline; injections; reading a grammar from a bundled pack
   (all bundled grammars are native).
3. **Components.** `weep-plugin` (no gpui): the host on wasmtime, `wit/pack.wit` (package
   `weep:pack@0.1.0`), capabilities, budgets, the compiled-form cache, restart on a trap. Its
   first world: actions, the test runner's dialect, the build tool's project, manifest help,
   with the imports above. A sample pack outside the workspace (`examples/pack`), as scoria's
   `examples/community-plugin`. Then move the Rust pack's libtest dialect and cargo's
   project onto the seam in its native form. Moving them into Wasm is not needed: the
   check is that the world can express them.
4. **The Plugins page.** Fleet's `open-plugins` and the Settings tool's Plugins page
   (left out until now, roadmap "Deliberate departures"): the installed packs, bundled first,
   each with its version, what it asks for, an on/off switch, the reason one failed to load.
   Install from a folder or a `.zip` by a path prompt, as `open` is. The form comes from Fleet's
   page as far as it shows installed plugins. Its marketplace half is not built.
5. **Tools and pages as data.** A tool in a panel as a tree or list model, status items,
   code vision and Goto groups, a settings page from a JSON schema.
6. **An index, if wanted.** A file on weep.cc listing packs with their version, address, size
   and SHA-256, fetched only with `weep.packs.index.enable` in the user's own settings. A pack
   from it is checked against its pin before it is unpacked, as js-debug's archive is
   (`weep-dap`'s `install`), and never updated unasked. No accounts, no ranking, no payments.
   Written in `weep-site`, which also gets a manual page for writing a pack.

## Step 3: status

Built on branch `lane/pack-host`: the host, its world, its tests, a sample pack. No app code
uses it yet.

- **`crates/weep-plugin`** (no gpui). `PackHost` holds the engine, the epoch ticker and the
  compiled-form cache; `PackHost::load` makes a `Pack` from a component's bytes and a
  `Setup` (the pack's id, its capabilities, the workspace's roots, its data folder, the
  process resolver, a wake callback, a process's time limit). A `Pack` lists its actions
  (`<id>:<action>`) and test runners and answers `check`, `run`, `pump`, `reader`/`feed`/
  `finish`, `project`/`launch`, `survey`/`complete`.
- **wasmtime 48.0.12, pinned exactly** (`=48.0.12`), with `default-features = false` and
  `std`, `runtime`, `component-model`, `cranelift`, `parallel-compilation`, as scoria. 48 is
  the newest long-term-support release (an LTS is every major divisible by 12): crates.io
  offers 52.0.0-rc.1 at most on 2026-12-19, so the next LTS, 60, is months away. 48 asks for
  Rust 1.95, below the workspace's 1.100. Step 2 needs this exact pin as well: tree-sitter
  0.27.3, the planned release for Wasm grammars, depends on `wasmtime-c-api-impl` ^48.0.11,
  which shares the Rust `wasmtime` 48 crate, so the host stays on the 48 LTS line at 48.0.11
  or later (not 49 to 51) and the two resolve to one wasmtime. No GPL crate comes in with it (`cargo metadata`:
  Apache-2.0 WITH LLVM-exception, MIT, Apache-2.0, Zlib, Unicode-3.0, BSD-3-Clause).
- **The world, `wit/pack.wit`** (`weep:pack@0.1.0`). Exports, each loaded only when the
  component has it, so a pack exports the parts it has: `actions` (`list`, `check`, `run`,
  and `resume`, called when a process the action started has output or ended), `test-runner`
  (the names of the runners it reads and a `reader` resource: `feed` a line, `finish`; the
  events are weep-run's `TestEvent` field for field, durations in milliseconds),
  `build-tool` (`project`: the manifest's text or its program's output to rows of a tree,
  each naming its parent's index, since WIT has no recursive types; `launch`: the run.json
  row an action starts, as JSON), `manifest-help` (`survey`: hints and findings with ranges
  and a fix's edit; `complete` at a char offset). Imports: `document` (`read`, `edit`),
  `workspace` (`roots`, `read`, `list`, `write`), `data` (`read`, `write`), `notify`,
  `processes` (`start`, `poll`, `stop`). Offsets and ranges are chars, as weep-text counts.
- **Capabilities** (`Capabilities`): a serde type for the manifest's `capabilities` table,
  camelCase keys, unknown keys refused, `network = true` refused, `processes` a list of
  programs; `check` refuses a blank or padded program. `grants` gives the Plugins page's
  words ("may run any program" for a shell or an interpreter), `widens` says whether a new
  version asks for more. Without its capability an import answers an error naming it.
- **Changes.** Only an action changes anything: `document.edit` collects edits (sorted, none
  overlapping, in the text's chars) for the app to make as one undo step; `workspace.write`
  of an existing file and `data.write` are held and made when the action returns `ok`, a
  workspace file only over the bytes it was read as; a write to a file open in an editor
  comes back as that editor's change (`Outcome::open_writes`). A check, a reader, a project
  read or manifest help that tries is refused.
- **Paths.** A workspace path is resolved (symbolic links and `..`) before it is checked
  against the resolved roots; a relative one is taken from the first root. A data name is
  plain parts only, and a link in the data folder that leaves it is refused.
- **Processes.** `start` takes a program exactly as the manifest lists it, never a shell
  line, with its arguments and a folder under the roots. The caller injects the resolver
  (`Setup::resolver`; the app passes `weep_toolchain::command`). Each process runs in a
  process group of its own (`taskkill /T` on Windows, as weep-format), killed whole on its
  time limit, on `stop`, on `Pack::stop_processes` (the workspace closed) and when the store
  is dropped: the pack dropped, or its instance started again. Output is read into the host
  by threads and waits there; `Setup::wake` runs when there is news, the app calls
  `Pack::pump`, which calls the action's `resume`, which polls. No call waits on a process.
  At most 8 run at once; 4 MiB of unpolled output is kept, the oldest lines dropped past it.
- **Budgets, restart, cache.** As scoria: a ticker advances the epoch every 5 ms, a check
  has 2 epochs, every other call 20. A call that runs over or traps is reported once and
  the instance is started again (its memory, its readers and its processes gone). The
  compiled form is kept with `Component::serialize` in the folder the caller gives, named by
  the SHA-256 of wasmtime's compatibility hash and the component, checked by a digest before
  `deserialize`, at most 64 entries; without a folder nothing is written.
- **One engine per host, not per process.** `PackHost::new` makes its own `Engine` with
  `epoch_interruption` on, and nothing in the crate is global, so other engines can exist
  beside it. Grammars (step 2) need a plain `Engine` of their own: tree-sitter's
  `WasmStore` traps on an engine with `epoch_interruption`. The app keeps the two apart.
- **Tests** (`cargo test -p weep-plugin`, no wasm toolchain needed: they load the committed
  `tests/guest.wasm`, 85 KB): capabilities refused and granted, every import without its
  capability, paths and links out of the roots, a write made only on `ok` and through an
  open editor, the data folder, a run and a check past their budgets then a fresh instance,
  a trap then a fresh instance, a cache hit and a damaged entry compiled again, a process's
  output through `resume`, an undeclared program refused, a check refused a process, a
  shell and its child killed together on a stop, on the pack's drop and on the time limit,
  the test runner's reader, a reader refused after a restart, the build tool's tree and
  launch, manifest help, and the sample pack loaded with its two parts alone.
- **`examples/pack`**: `pack.toml` and a Rust component with one action (Count words) and
  the test runner `tap`. Its own world imports `document` and `notify` and exports
  `actions` and `test-runner` only. `jig pack-guest` builds it and the test guest
  (`nix-shell -p lld wasm-tools` on NixOS).
- **The feature.** `crates/weep` has `plugins = ["dep:weep-plugin"]` in its default
  features; `cargo check -p weep` builds with and without it.

Measured on Linux x86-64, 2026-12-19, release builds, stripped:

- `weep` with and without `plugins`: 82,353,344 and 82,332,864 bytes, 20 KB apart. That is
  only because no app code calls the host yet, so the linker drops wasmtime whole.
- What the host costs once it is called: a small program that loads a pack through
  `PackHost::load` is 14,394,464 bytes, against 385,984 for the same program without it,
  so 14.0 MB (13.4 MiB). Scoria's 13.7 MB holds. Expect the app to grow by about that much
  once step 4 uses the host.
- The 85 KB test guest compiles in 21 ms with a cache to write, and loads from the cache in
  0.56 ms.

What is left of step 3:

- The app: a `PackHost` per process with the cache under WEEP's cache folder, packs loaded
  from `weep-pack`'s folders, actions in Goto and the keymap, `Outcome` applied (edits as
  one undo step, writes through open editors), `pump` on `wake`, notices as notifications,
  processes stopped when a workspace closes.
- Where it meets `weep-pack`: the manifest's `capabilities` table deserializes into
  `weep_plugin::Capabilities` (then `check`), and the pack's id and folder give `Setup`'s
  `id` and `data_dir`. Which parts a pack has (its actions, runners, build tool, manifest
  help) the host learns from the component; the manifest's parts and the component's
  exports should be checked against each other by `--check-pack`.
- Moving libtest's dialect and cargo's project onto the seam. The world can carry their
  shapes, but the native seams cannot take a pack's answers as they are: weep-run's
  `Suite::kind` and `Dialect`'s sides and unit are `&'static str`, `Dialect` is function
  pointers, weep-cargo's `Action::id`, `Preset` and `Words` are `&'static str`, and
  weep-crates' `Help` is a static row. They need owned strings before a pack fills them.
- The world covers a runner's reader, not the rest of weep-run's `Runner` (which command is
  a test run, the plan's command, rerun of the failed, debug of one, a source file's tests)
  nor `Dialect`'s name splitting and failure reading; weep-cargo's choices (check boxes,
  presets, settings); weep-crates' `plan` and the network. Each is added when a pack needs
  it.

## The join: format, host and app

Built on branch `lane/pack-wire` (2026-12-19): step 1's format and step 3's host are one
thing, and the app runs a pack's actions.

- **One manifest type, one id rule.** `Capabilities` (with `check`, `grants`, `widens`,
  `runs_anything`, `none`) and `valid_id` moved from `weep-plugin` to `weep-pack`
  (`capabilities.rs`); `weep-pack`'s own copy and `is_pack_id` were deleted. `weep-plugin`
  depends on `weep-pack` and re-exports both, so `pack.toml`'s `[capabilities]` parses
  straight into the type the host runs under, and `weep-pack` needs no wasmtime for it (only its optional `wasm-grammars`, step 2, brings one, through tree-sitter; `weep-plugin` now also pulls in `weep-pack`'s own dependencies, `weep-lang`, `weep-syntax`, `weep-settings`). The two
  copies differed: the host's `network = true` fails the parse (it now does in the
  manifest), the format's refused a program with a space; `check` now does both (a bare name
  with a space is a command line; a path may have one), and ids are at most 64 bytes.
- **Code packs load.** `parts` (`CodePart`) is new in the manifest; `part_problems` compares
  it with what a component exports (missing or undeclared, each an error). `weep_pack::load`,
  `start`, `read_folder` and `check_folder` take the `worlds` the caller's host speaks:
  `weep_plugin::WORLDS` (`weep:pack@0.1.0`) with the `plugins` feature, none without, where
  a pack with code is refused "built without the `plugins` feature". `Pack::component` and
  `Pack::data_dir` name its files. `weep --check-pack` compiles the component (nothing
  cached), loads it with the manifest's capabilities, compares its exports with `parts` and
  lists its actions and test runners (`pack_host::check_component`). The sample pack's
  manifest declares `parts = ["actions", "test-runner"]`.
- **The app** (`crates/weep/src/pack_host.rs`, plain and tested; `workspace/packs.rs`).
  `main` keeps the loaded packs with code (`pack_host::set_loaded`). One `PackHost` a process,
  made when the first pack starts, its cache in `weep/packs` under WEEP's cache folder
  (`pack_host::cache_dir`). A workspace starts a pack's instance the first time one of its
  actions is wanted: Goto's Actions list shown (not Goto opened on another list), or a chord
  pressed. Its `Setup`: the workspace's root, `data/` only with `data`, `weep_toolchain::command`
  as the resolver, a wake that sends the pack's id down a channel whose task calls
  `Pack::pump` on the main thread. A pack that cannot start (a bad component, exports unlike
  its `parts`) is said once and not tried again in that workspace.
- **Actions.** `<id>:<action>` (`docs/weep-ids.md`) is bound from `keymap.json` like any
  action: `keymap.rs` binds `pack_host::RunPackAction { id }` in the workspace for an id of an
  enabled pack that declares `actions`, without starting it. Goto's Actions list asks each
  action's `check` once per opening (2 epochs in the host) and lists those that pass under
  the pack's name for them, with their chord; the list asks the workspace
  (`GotoEvent::WantPackActions`) when it first shows. `run` gets the active editor's
  document and the other open editors' texts.
- **Outcomes** (`pack_host::steps`, tested): the document's edits through its editor's
  `replace_ranges_in_place`, one undo step, refused whole if one leaves the text; an
  `open_writes` entry as the smallest edits from the editor's text to the new one
  (`weep_format::minimal_edits`, CRLF read as LF), one step per editor; workspace writes
  are on disk already; notices as Info toasts titled with the pack's name; failed writes as
  errors. A `resume`'s outcome is made the same way.
- **Failures.** A guest's `Err` is an error toast each time. A run, check or resume that
  runs over its budget or traps (the instance restarted) is said once a session per pack
  (`pack_host::Reported`), and always on standard error.
- **Processes** are stopped (`Pack::stop_processes`) when the workspace's window closes and
  when the app quits (`workspace/closing.rs`); dropping the pack does the same.
- **Seen headless** (2026-12-19, `xprobe.py` on display 180, a debug build through
  `WEEP_EXE`, `XPROBE_KEEP_CONFIG=1` over a scratch `WEEP_CONFIG_DIR` holding
  `packs/sample/` (`examples/pack`'s `pack.toml` and `pack.wasm`), `weep.packs.enabled:
  ["sample"]` and a `keymap.json` binding `ctrl-alt-w` to `sample:word-count`; a workspace
  with one `notes.txt` of seven words): Ctrl+Shift+K, "Count" lists "Count words" first with
  its chord Ctrl+Alt+W; Enter shows the toast "Sample / 7 words" and the bell's count 1;
  Ctrl+Alt+W shows it again, the count 2. The compiled form was written to the run's
  `XDG_CACHE_HOME/weep/packs/` (127 KB), nothing under the real home. `weep --check-pack` on
  a copy of the sample says its action and test runner and "ok"; with `parts` changed to
  `["actions", "build-tool"]` it says both mismatches and exits 1.

Left of the join: the Plugins page and the refusals' notifications (step 4, lane
`pack-page`); a pack's test runner, build tool and manifest help in the app (the native
seams take owned data first, lane `pack-seams`); a pack's roots beyond the workspace's
one root; `widens` read at start (nothing remembers a pack's last granted capabilities
yet); a pack's process's missing program said as a missing server is.

## Left open

- The world's first version is guesswork until a pack from outside is written against it.
  Mark it experimental in the manual, as scoria does, until two packs not written by WEEP's
  authors use it.
- Languages other than Rust for components: a component toolchain works, unmeasured here.
- Whether `processes` should also cover a debug adapter's or a server's start, or whether those
  stay rows the host starts. Rows for now: they need no code.
- macOS signing: a `.wasm` is data, so nothing to sign. Checked against nothing yet.
