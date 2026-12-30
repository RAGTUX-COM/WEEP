# Packs and plugins

Decided 2026-12-19 with the owner. Steps 1 (the format), 2 (a pack's grammar as Wasm), 3 (the
host, joined to the format and to the app), 4 (the Plugins page), 5 (what a pack shows,
`weep:pack@0.2.0`) and 6 (the pack index on weep.cc) are built. Since 2026-12-20 a pack
enabled, disabled, installed, updated or removed takes effect while WEEP runs ("What is live"
below). Rule 8 of admission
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
  has: `actions`, `test-runner`, `build-tool`, `manifest-help`, and from `weep:pack@0.2.0`
  on `tool`, `status`, `settings`, `code-vision`, `goto`; a 0.2.0 part under a 0.1.0 world
  refuses the pack), and a `[capabilities]` table
  with the keys below (`processes` a list of program names). A key the format does not know
  refuses the pack, at the top level as in `[capabilities]`. `network = true` refuses it. A
  `world` without a `pack.wasm` or `parts`, a `pack.wasm` without a `world`, a world the host
  does not speak, and any code in a build without the `plugins` feature refuse it too. An
  optional `[install]` says how to get the programs `processes` lists ("Capabilities").
- **The rows.** `languages.toml` holds `[[language]]`, `[[server]]` and `[[formatter]]`
  tables with `weep-lang`'s field names (`file_names`, `line_comment`, `root_markers`; `interpreters`: the programs whose `#!` line
  makes a file with no extension and no row the language's; `syntax_errors = false`: what the
  pack's grammar cannot read is no problem of the file). A row
  leaves out what it does not set: rung 0's value for a language (`auto_pairs` on), and
  `Server::BLANK`'s for a server. A pair is a two-item array (`block_comment = ["/*", "*/"]`),
  a test runner is `{ run_type = "cargo", runner = "libtest" }`, and an enum is its variant's
  snake_case name (`roots = "marker"`) or a one-key table (`marker = { files = ["*.x"] }`,
  `tsdk = { arg = "--tsdk=" }`). A server's `defaults` and `init_options` stay JSON text in a
  string. A formatter's mode key is one of Fleet's three modes, or with `mode_switch = true` a
  boolean (Fleet's `go.imports`: `mode_default` then `enabled` or `disabled`); its `glob_key`
  may be left out (the glob is `glob_default`); `params_key` names a key for more arguments
  and `params` those of them that are settings of a server's tool's server (`{ flag =
  "-local", setting = "local" }`). A key the format does not know refuses the file. A test writes every row of the
  table in this form and reads it back equal (`toml_rows.rs`), so no row needs Rust. A
  language's `manifest_alone` (on unless set) says whether one of its `manifests` alone makes
  the language present; Python's is off (`pyproject.toml` is read only beside a `.py` file,
  rule 4), added on branch `lane/py-build`. A manifest is a file's whole name, or, written
  `*.<extension>`, any name ending so whatever the case (a file named after its project:
  `*.csproj`, `*.sln`; `weep_lang::manifest_named`, and `weep_cargo::build::discover` reads
  the same two forms), added on `lane/dotnet5` for the C# and F# pack's rung 5. A server's `install.into_folder` names its
  `manager`: `npm`, `uv` or `dotnet` (the C# and F# pack's rung 1, `docs/csharp.md`: `dotnet
  tool install --tool-path <WEEP's folder> <id>`, one package, a pin written `<id>@<version>`);
  another manager gives the line alone. A server's `environment` (added on branch
  `lane/dotnet-tools`) names the family of tools whose variables its process gets,
  `"dotnet"` the only one (`weep_toolchain::environment_of`: telemetry and the first run's
  side effects off, Hot Reload's hooks taken away, a short `TMPDIR`, `DOTNET_ROOT`); a
  formatter's `runs.cli` takes the same `environment`, and `source = "dotnet_tool"` with
  `configs = [...]` for a tool a project keeps as a .NET local tool (`npm` is the default
  source). Two language fields came with the C# and F# pack's rung 6 (branch `lane/dotnet6a`):
  `test_names`, how a test is named from what it tests, each with `{}` for the tested name
  (`["{}Tests", "{}Test"]`, the common test-to-tested jump's rule), and `output_links`,
  regular expressions with the groups `path` and `line` (and an optional `column`) for the
  places the language's tools print their own way, made links in run, debug and test output
  and the terminal while the language is present (a .NET stack frame's `in <path>:line <n>`).
  Two more came on `lane/dotnet-left`: a language's `manifests_beside`, files that get its
  manifest help only beside one of its `manifests` (`Directory.Packages.props`), and a server's
  `project_said`, a notification of a loaded project read for what the project lacks (its
  fields in `docs/weep-ids.md`).
  A server's `bundles` (the Java and Kotlin pack's rung 4, `docs/java.md`,
  "Rung 4: debug") names plugins the server loads from files handed at its start, `bundles =
  { at = "bundles", names = ["java-debug"] }`: each name's file, where it is on this machine
  (`weep_dap::bundle_file`: java-debug's jar, the user's VS Code extension or the release
  installed into WEEP's folder on a click), goes into the list at `at` (dotted) in
  `initializationOptions`; a name with no file is left out and the server starts without it.
  JDT LS' `bundles` is the one so far; a server's plugin installed on a click starts its
  running servers again with it. The same pack's other fields: a server's `network_key` (rung 1:
  a key of the user's own settings that, true, starts the server under `<environment>.online`
  in place of its `environment`, `"jvm"` here: the family that keeps a JVM and the Gradle
  daemons it starts from resolving any host name), and a language's `more_build_tools` (rung
  5: `[{ name = "maven", manifests = ["pom.xml"] }]`, further build tools beside `build_tool`
  with their own manifests, for a language two build tools build; a build tool is claimed
  once a pack, whichever of its rows name it).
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
  A test runner or build tool a pack's component supplies is named `<id>:<name>` in its rows
  ("Seams" below); a bare name is a native one's.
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
once a run, as a missing server is (`workspace/smart/install.rs`): where it was looked for, and
the pack's install line. A pack may carry one in `pack.toml`:

```toml
[install]
line = "npm install -g some-tool"          # shown as it is, never run as a line
into_folder = { manager = "npm", packages = ["some-tool"] }   # optional
```

With `into_folder`, the notice has a link that runs the manager (`npm`, the one WEEP knows to
install into a folder; found on `PATH`) as `npm install --prefix <folder> --no-audit --no-fund
<packages>` into `pack-tools/<id>/` in WEEP's config folder, only on that click (rule 4). A
package named like an option (`-x`) or with a space is refused with the manifest, and so is an
`[install]` on a pack that lists no `processes`. The pack's bare program names are looked for
in that folder's `node_modules/.bin` first, then through the toolchain's resolver and `PATH`.
The folder is apart from `packs/<id>/`, so an update of the pack keeps what was installed.

**What was granted** is kept in `packs-granted.json` in WEEP's config folder: the capabilities
of each user pack when it was turned on (the Plugins tab's switch records them; a pack enabled
by hand in the settings file, with no record, is recorded as it asks now). A pack whose
manifest asks for more than its record (`Capabilities::widens`) is refused, turned off (its id
taken out of `weep.packs.enabled`) and said, at start, on an install over it and whenever the
packs are loaded again; its new asks are recorded as seen, so turning it on again, in the tab
or by hand, is the user's grant.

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

   **Rust, TOML, Markdown, SQL, CSV and TSV** (2026-12-19, branch `lane/pack-rows-rest`)
   moved the same way: four more bundled packs, `packs/rust/` (Rust and rust-analyzer with
   its extras), `packs/toml/`, `packs/markdown/` and `packs/sql/` (SQL, CSV and TSV). Their
   rows were compared field by field with the Rust rows in one commit, the Rust rows deleted
   in the next, and every language, server and formatter of the table, dumped in order with
   `Debug` before and after, came out byte-identical. They keep Fleet's keys
   (`rust-analyzer.*`) and the native names (`cargo`, `libtest`, `flycheck`, `lldb-dap`, the
   toolchain kind `rust`), which a pack from outside could not use. So `weep --check-pack` passes `packs/toml`,
   `packs/markdown` and `packs/sql` (with the note that the bundled pack of that id must be
   disabled first) and refuses `packs/rust` as a pack from outside, as it reports
   `packs/c-cpp`'s `lsp.clangd.arguments`: `libtest` and `cargo` not named `rust:<name>`,
   `rust-analyzer` not under `rust.`. That is the namespace rule, not a gap in the format;
   the bundled pack passes the bundled claims (`the_bundled_packs_pass_their_own_checks`).

   - **The boundaries** are what a user would look for in the Plugins tab, within the one
     constraint that a pack's rows are together in the table's order (a part of `PARTS`), so
     that the table is unchanged with every pack on. Rust is one pack with its server:
     rust-analyzer serves nothing else, and the tools behind Rust's names are Rust's. TOML
     cannot join it or Markdown: its row stood between JSON and jig, apart from both, and it
     is a language of its own (Cargo's manifest is one TOML file among many; `pyproject.toml`
     is another). Markdown is a pack of its own: what it gives (the preview and the
     `markdown/*` edits) is a writer's, not a database's. SQL, CSV and TSV
     are one pack: they are the database tools' languages (`docs/databases.md`), CSV and TSV
     known by name so a result exported or a file a query reads is told from plain text.

   **YAML** (2026-12-27, `docs/yaml.md`) is a bundled pack written as one from the start. Its
   server row has two parts another pack may use: `after_initialized` (notifications without
   parameters sent after the handshake) and `environment = "node.confined"` (a Node.js server
   that reads its workspace's files alone). Its grammar and server are named from another
   pack's row by `grammar = "yaml"` and `servers = ["yaml"]`.
   - **What a disable does** (`weep.packs.disabled`, the Plugins tab's switch; tests in
     `weep-lang` and `weep-pack` disable each pack and check that only its own rows go, the
     rest in order and unchanged). With a pack on, nothing changes. Off:
     - `rust`: a `.rs` file is plain text, no rust-analyzer starts, and no row names
       `cargo`, `libtest`, `flycheck`, `lldb-dap` or the `rust` toolchain kind, so the Cargo
       tool, Tests, Coverage, the checker's and toolchain's items and the `Cargo.toml` help
       are never offered (rule 4 asks for a row; `Cargo.toml` stays a TOML file). A
       workspace without Rust is as it was: nothing of Rust showed there before either.
       A `cargo` row of `run.json` names no language then. The debugger console still colours its input
       with Rust's grammar, as it does whatever the program's language.
     - `toml`: a `.toml` file is plain text. `Cargo.toml`'s help keeps working: it is
       found by Rust's row (`manifests`) and reads the text itself (`weep-crates`' `toml`).
     - `markdown`: a `.md` file is plain text, so the preview, its layout button and the
       `markdown/*` edits are not offered (they ask for Markdown's grammar on the editor).
     - `sql`: `.sql` is plain text with no comment marks; it is still a console by its
       extension (`workspace/console.rs`, `is_sql`), and the database tools show by file
       names as before; `.ddl` is no longer a console. CSV and TSV lose their names only:
       a CSV file opens as a table by its extension (`weep-db`'s `csv`).
     A grammar WEEP ships whose language's pack is off is given to no file and to no
     embedded range (`weep-syntax`'s `from_injection` asks for the row; a code fence in the
     Markdown preview already went through the table), so a `<style lang="toml">` in a
     component asks for no row that is not there. SQL's grammar stays behind the `sql`
     feature: the row is the same with or without it, and without it a `.sql` file is plain
     text with its name and comment marks, as before.
   - **Left in `table.rs`:** nothing but `PACKS` and `PARTS`: the web rows moved too ("The
     web rows" below), and with them `TEXT` and the shared constants.

   **How the table is loaded.** The lookups (`weep_lang::language`, `of_path`, `server`,
   `of_run_type`, `of_manifest`, `present`) read a process-wide table (since 2026-12-20 one
   that is swapped while WEEP runs, "What is live" below; at first it was a `OnceLock`).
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

   **Left:** reading a pack's
   `snippets/`, `themes/` and `keymaps/` (`--check-pack` notes them as not read); a check
   of Fleet's own key prefixes against a pack's id (only the prefixes the bundled rows use
   are reserved; Fleet's list is in `tools/fleet-probe/out/`, which is not in the
   repository); whether a pack's toolchain, adapter, test runner, build tool or checker
   names something WEEP has code for (those crates are not `weep-pack`'s dependencies; an
   unknown name does nothing). No bundled row is Rust's any more (the web rows and JSON's:
   "The web rows" below). `c-cpp` keeps Fleet's
   `lsp.clangd.arguments`, which a pack from outside could not use, so `--check-pack
   packs/c-cpp` reports it; that is the namespace rule, not a gap in the format.
   **The web rows** (2026-12-19, branch `lane/pack-rows-web`): JavaScript, JSX, TypeScript,
   TSX, HTML, CSS, SCSS, Less, JSON, JSONC, Vue, Svelte and Astro, their nine servers and the
   three formatters left `table.rs` and `formatters.rs` for three bundled packs:

   | Pack | Languages | Servers | Formatters |
   | --- | --- | --- | --- |
   | `web` ("Web") | TypeScript, TypeScript React, JavaScript, JavaScript React, HTML, CSS, SCSS, Less | `typescript`, `eslint`, `html`, `css`, `tailwind` | `stylelint`, `eslint`, `prettier` |
   | `json` ("JSON") | JSON, JSONC (`tsconfig.json` and its kin) | `json` | |
   | `web-frameworks` ("Vue, Svelte and Astro") | Vue, Svelte, Astro | `vue`, `svelte`, `astro` | |

   - **Why these three.** A user switches a pack off in the Plugins tab for what it is to
     them. `web` is "I write for the browser or Node": the script and markup languages share
     the TypeScript server, ESLint, Node.js, js-debug, the test runners and the reformat's
     tools, and HTML's `<script>` and `<style>` are JavaScript and CSS. `json` stands alone
     because JSON files sit in projects of every language (a Rust or C project wants the JSON
     server without the web's tools). `web-frameworks` is the components, which a plain
     TypeScript project never needs. Tailwind's server is `web`'s, not the frameworks': it
     joins HTML, CSS and the scripts as it joins the components, so turning the frameworks
     off keeps it on a plain HTML and CSS project; and a pack's server must be named by one
     of its own languages ("no language of the pack names the server"), so a Tailwind pack
     of its own, with no language, would be refused. The formatters are `web`'s: their globs
     take the components too, but they run on their own (ESLint's fix through `web`'s ESLint
     server).
   - **Cross-pack rules.** A bundled pack names only its own rows and those of packs before
     it in the table: `web-frameworks` names `web`'s TypeScript server, ESLint and Tailwind
     (and Svelte's `told_of` the four script languages; Vue's relay and the three
     `ts_plugin`s ride `web`'s TypeScript server). `json` and `web` name nothing of another
     pack (`tsconfig.json` is a file name in `json`'s JSONC row; the TypeScript server's root
     markers are file names, not rows). `weep_pack::load` now checks a bundled pack's rows as
     any pack's (`claims::problems` with `bundled = true`: its keys and native names allowed)
     against the table so far, so with `web` in `weep.packs.disabled` the frameworks' pack is
     refused, its reasons "the language `vue` names no server `typescript`" (and the others)
     and "it needs the bundled pack web, which is disabled (weep.packs.disabled)", and it
     leaves no row; the notification and the Plugins tab say so. Disabling `json` or
     `web-frameworks` leaves every other pack loading. `Server::install_folder` looks for the
     rows of one package in the bundled table with every bundled pack on before the run's,
     so the JSON server's folder stays `eslint` (the folder an install made before) with
     `web` off, and whatever the order.
   - **A claim relaxed.** A test runner named on several of a pack's languages was "claimed
     twice in the pack"; the web pack's four script rows share theirs, so a pack claims a
     test runner once however many of its rows name it. Another pack's claim still refuses.
   - **The order.** Three packs cannot keep the old table's order, whose web rows were
     interleaved with JSON's, Markdown's and the databases' (and the JSON server sat between
     the CSS server and the frameworks'). So a commit first moved the Rust rows into the
     packs' order, with the rows themselves unchanged (a dump of every language, server and
     formatter compared as a set of rows: the same 37), and then the move replaced them
     with the packs: the dump of the whole table in order was byte-identical before and
     after. Merged with `lane/pack-rows-rest` (Rust, TOML, Markdown and SQL as packs), the
     table dumped the same, byte for byte, as this branch's before the merge, and as a set
     of rows the same as `packs`' before it. The table is now the packs `rust`, `c-cpp`,
     `toml`, `jig`, `web`, `json`, `markdown`, `sql`, `web-frameworks` (since the merges of
     2026-12-20 also `python` after them, then `dotnet` (C#, F#, Razor), then `go` (Go and its module files, gopls,
     2026-12-22), and CMake's row in `c-cpp`), and `table.rs` holds
     only `PACKS` and `PARTS`; the servers rust-analyzer, clangd, jig, typescript, eslint,
     html, css, tailwind, json, vue, svelte, astro. Nothing reads the order between these
     rows but `present`'s list (`package.json` gives JavaScript, then JSON) and
     `install_folder`, fixed above; the lookups by path, id, run type and manifest give the
     same answers.
   - **The proof.** `toml_rows`' test compared the three packs' rows with the Rust rows field
     by field (`ceacbab`) before the Rust was deleted; now `the_web_packs_are_read` holds
     their key fields and their place, `a_disabled_bundled_pack_leaves_no_row` takes each
     bundled pack out in turn, and `weep-pack`'s
     `disabling_each_bundled_pack_leaves_the_others_or_refuses_with_the_reason` loads the
     table with each one disabled. `weep-syntax`, `weep-lsp` and the app's tests find the rows
     without any setup, as before: the bundled table is read on first use.
   - `weep --check-pack packs/<id>` on each says what a third party's copy would be refused
     for: the keys outside `<id>.` (`weep.vtsls`, `editor`, `tailwindcss.languageServerPath`,
     `nodejs.editor.formatOnSave.*`, `prettier.*`, ...) and, for `web`, the native runner and
     build tool names (`vitest`, `npm`, ...). That is the namespace rule a bundled pack is
     exempt from, not a gap in the format. Each ends "not a pack WEEP would load" and exits
     1, with no other error: `web` 25 (four runners and `npm`, twenty keys), `json` one
     (`weep.json`), `web-frameworks` 18 (its servers' `weep.` sections); each also notes that
     the bundled pack of its id must be disabled first.
     A copy installed before WEEP bundled a pack of its id (the index's Docker, before 0.9) is
     superseded, not refused (2026-12-27, `Loaded::superseded`): the bundled one is used, one
     notification says so once, and the copy's row in the Plugins tab says it can be removed.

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
     problems unless its row says `syntax_errors = false`. It hosts no embedded language and is never embedded. A runaway external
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

   **Built** (2026-12-19, branch `lane/pack-page`):
   - Fleet's page was looked at first (Fleet 1.48.261 headless, offline; `docs/fleet-probe.md`,
     "The Plugins tab"): an editor tab "Plugins" with a puzzle icon, a list column (a search
     field, "Bundled 69", rows with the plugin's picture, its name over its vendor and a
     "..." whose menu is Mark as Required for Workspace and Remove; "Results N" while
     searching, which offline filters the installed plugins) and the selected plugin's detail
     beside it (a large picture, the name, the vendor, Remove and Mark as Required for
     Workspace, the description). No switch: Fleet disables nothing, it removes.
   - `plugins_view.rs` draws that form for the packs: "Bundled" then "Installed" (the user's
     packs, an id enabled with no folder last), each row with the pack's picture, its name, its
     version and id (or "Not loaded"), a check box that is the switch, and the "...": Enable or
     Disable, Remove for a user's pack. The detail: the name, version and id, Remove (a user's
     pack, Fleet's primary button), Enable or Disable, when the change takes effect, the
     description, why it is not loaded, what it gives (languages, servers, formatters), what it
     asks for in plain words (`processes` lists its programs; a shell or an interpreter says
     "may run any program", in the danger colour) and its folder. The search field filters by
     name, id and description ("Results N"). Fleet's marketplace half is not built.
   - The switch writes `weep.packs.enabled` (a user's pack, appended or taken out) or
     `weep.packs.disabled` (a bundled pack) into the user's own settings file through
     `settings::set_value`, never a workspace's (`Selection::switched`, tested). Until
     2026-12-20 the table was made once a run and the row said "On at the next start of
     WEEP"; now the change is made at once ("What is live") and the toast says "Zig is on".
   - `open-plugins` is bound: the Settings tool's "Plugins" link (inert until now), the gear's
     Plugins row (Fleet's place: after Theme), File › Settings › Plugins... and Go to Action.
   - Install from Disk... (the gear beside the field, the link under an empty "Installed",
     `weep/install-pack`): a path prompt as `open`'s, starting at the home folder.
     `weep_pack::install` (tested): a folder is copied, a `.zip` unpacked (the `zip` crate,
     deflate only) into a hidden folder of `packs/` first, an entry that would land outside
     it (absolute, `..`, a drive, a NUL) or a link refusing the whole archive, at most 256 MB;
     the pack is found at the archive's top or in its one folder, copied under its id, checked
     with `check_folder`, and only then moved to `packs/<id>/`. A pack whose id is installed
     already was refused (remove it first) until 2026-12-20. It is left off, its id taken out of
     `weep.packs.enabled` should an old entry name it. A failure keeps the prompt open with
     the reasons. Remove asks with Fleet's confirm dialog, then takes the id out of
     `weep.packs.enabled` and deletes the folder (a link is removed, not what it points to).
     Since 2026-12-20 a pack whose id is installed already is **updated in place** (the new
     folder checked first, the old one replaced whole; a link in its place is refused): it
     keeps its on or off, unless the new version asks for more, which leaves it off.
   - Notifications, each with a "Plugins" link: a pack refused at start (in the first window,
     once a run; standard error still has it), and a workspace's `weep.packs.recommended`
     naming packs that are not on, once a workspace and list (`packs-recommended-said` in
     WEEP's config folder).
   - Both skins: the tui form is the Settings tab's (`docs/tui-skin.md`, "Plugins").
   - **Mark as Required for Workspace** (2026-12-20): the row's "..." menu has it first, as
     Fleet's, and the detail has it as a secondary button after Remove and the switch; it
     writes the pack's id into the workspace's own `weep.packs.recommended`
     (`.weep/settings.json`, through `weep-folder`'s rules: read over `.fleet`'s, written to
     `.weep`'s), and "Unmark as Required for Workspace" takes it out (the key goes with the
     last id). It enables nothing; the detail says "Required for this workspace". Fleet's
     wording of the unmark was not seen (an estimate).
   - **Left:** pictures of a pack's own (every row has the
     generic puzzle); the keyboard's Tab stops through the page (Up, Down and Enter work from
     the field). The page's capability words are `plugins_view/rows.rs`'
     `capability_words` over `weep-pack`'s `Capabilities`; step 3's `weep_plugin::Capabilities::grants`
     words the same table its own way. Once one type serves both crates (`lane/pack-wire`), one
     list of words should go. The page calls nothing of the host.
5. **Tools and pages as data.** A tool in a panel as a tree or list model, status items,
   code vision and Goto groups, a settings page from a JSON schema. **Built** (2026-12-19,
   branch `lane/pack-ui`; "Step 5: status" below).
6. **An index, if wanted.** A file on weep.cc listing packs with their version, address, size
   and SHA-256, fetched only with `weep.packs.index.enable` in the user's own settings. A pack
   from it is checked against its pin before it is unpacked, as js-debug's archive is
   (`weep-dap`'s `install`), and never updated unasked. No accounts, no ranking, no payments.
   Written in `weep-site`, which also gets a manual page for writing a pack. **Built**
   (2026-12-20, branches `lane/pack-index` here and `pack-index` in `weep-site`; "Step 6:
   status" below).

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
- The seams take a pack's answers now (branch `lane/pack-seams`, "Seams" below); the app
  registers a loaded pack's parts with `weep_plugin::seams::register` (the wire lane's).

## Seams

Built on branch `lane/pack-seams`: the three seams a pack's code fills take owned or shared
data, and each finds a name among its native implementations and those supplied at run time.

- **weep-run** (`testing::runner`). `Suite::kind`, `Runner::id` and `Dialect`'s sides and
  unit are `Cow<'static, str>`; `Dialect`'s three rules and `Runner::plan` are `Func`s (a
  native `&'static` function or an `Arc`'d one that holds what it calls), called as before,
  `(dialect.path)(name)`. The supplying side is the trait `External` (a reader for a run, a
  dialect, plain by default); `Runner::external(id, external)` makes it a `Runner` that runs
  its row's command as it resolves, with none of a native runner's extras, and
  `own_rows_only`: it says yes to every command, so only rows of its own run.json type go to
  it, never a `command` row (`pack::test_runner_of` skips it). A reader that cannot be made
  says why in the console and leaves the lines there.
- **weep-cargo**. `Action::id`, `Preset` and every field of `Words` are `Cow<'static, str>`
  (`Project::presets` hands back a `Cow` of a slice); `BuildTool::id` is too, and its
  `loader` is a native function or a `build::External` (`BuildTool::load(dir)`).
  `BuildTool::external(id, words, external)` makes one with no messages, coverage or places;
  `Words::named(name, manifest)` gives one known by its name alone WEEP's sentences and the
  build tool's tool's own icon. The app keeps the words it draws as `&'static str`
  (`cargo_tool::fixed`: a native word as it is, another kept once per distinct text).
- **weep-crates** (`help`). `Help::build_tool` is `Cow<'static, str>` and its `opener` a
  native function or a ready `Helper` (`Help::open(cache)`). `Help::external(name, helper)`
  has no lock file, cache or settings key: no network.
- **Registries.** Each crate has `register`, `unregister` and the lookups it had
  (`testing::runner`, `weep_cargo::build_tool`, `weep_crates::help`), which return an `Arc`
  where they returned a `&'static`: the native ones first, then those supplied. A supplied
  name must be `<pack-id>:<name>`, both parts present: one without a `:` is refused, so a
  pack never takes or shadows a native name (`cargo`, `npm`, `libtest`, `vitest`). npm's
  build tool and help stay in `weep-npm`, beside cargo's in the lookup of `pack.rs`.
- **The naming decision.** A pack's rows name its runners and its build tool
  `<pack-id>:<name>`, never by a bare name: a runner's `<name>` is one of the dialects its
  component lists (`test-runner.dialects`), and a build tool's `<name>` is the rows' choice
  (the component exports one build tool and one manifest help; the help is found by the
  build tool's name, as a native help is). So names from two packs never meet, the
  registry knows whose part a name is, and the form is the one a pack's actions already
  have (`<id>:<action>`).
- **The adapter** (`weep_plugin::seams`, no feature). `PackRunner` (an `External`: a
  `Pack::reader` per run, each line through `feed`, `finish` at the end, the world's events
  turned into weep-run's; a call that fails says so in the console once and leaves the rest
  of the run's lines there), `PackBuildTool` (the first of the row's manifests in the
  folder, its text to `Pack::project`, the rows as `build::Node`s, an action's launch
  through `Pack::launch` as the run.json row), `PackHelper` (`survey_at` and `complete_at`
  through the pack, `plan` answering "cut short, typing asks again"). The pack is held as
  `Arc<Mutex<Pack>>` (`seams::Shared`). `seams::register(pack, rows)` registers every
  dialect as `<pack-id>:<dialect>` and, for each build tool the pack's rows name, its build
  tool and help where it exports them, refusing a row that names another pack's; what it
  returns (`Registered`) takes them away again.
- **What weep-pack's claims need** (the wire lane's crate, not changed here). Today a pack's
  rows may name a test runner or build tool by any name not taken. For a pack from outside,
  `claims::problems` should also refuse a `test_runners` name or a `build_tool` that is not
  `<id>:<name>` with its own `id` and a non-empty `<name>` ("the test runner `x` is not named
  `<id>:<name>`"), as the registries do; a bundled pack keeps native names. Whether a
  runner's `<name>` is one of the component's dialects, and whether a row naming a build
  tool has a component exporting one, is known only once the component loads: `--check-pack`
  and the load should check them there (`Pack::dialects`, `has_build_tool`).
- **Tests.** Each seam with a runtime-supplied double (`runner::tests`, `weep-cargo`'s
  `lib.rs`, `help::tests`: found by name, read, gone after `unregister`, a native name
  refused); `crates/weep-plugin/tests/seams.rs` end to end: the sample pack's TAP lines in,
  the Tests tool's events and tree out (`sample:tap`), a reader lost to a restart, the test
  guest's project, launch, survey and completion found as `tasks:tasks`, another pack's
  build tool refused.

What the first world still lacks against the native traits, none of it added here (each is
added with a pack that needs it, and its tests):

- weep-run's `Runner`: which command is a test run (a pack's runner takes its own rows'
  commands as they are), `weep.tests.runner`'s variants, the machine's setup, the plan's own
  command (a reporter's flags), rerun of the failed, the fallback form, a listing, debug of
  one test, a source file's tests in the gutter.
- `Dialect`: name splitting (a pack's names are each one row), failure reading from output
  (a pack says a failure itself with the `failure` event), the comparison's texts, the
  sides' words and a benchmark's unit (plain: `left`, `right`, `ns/iter`).
- weep-cargo: choices (check boxes, `toggle`, `retain`), presets, settings and notes, the
  build tool's own words and icon, machine-read messages, coverage, places in the manifest.
- weep-crates: `Helper::plan` (answered "cut short"), the lock file, the registry's cache
  and the network (refused by the capabilities anyway), `filter_text`.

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

- **Behind the seams** (after `packs` brought steps 2 and 4 and the seams lane). Once the
  workspace's languages present include one of a pack's rows' languages (the index walked,
  `workspace/workbench.rs`), a pack with a test runner, build tool or manifest help is
  started once a process (each call given its workspace's roots, "What is live") and registered with
  `weep_plugin::seams::register` (its rows' build tools as `BuildToolRow`s); each workspace
  using it is counted, and when the last closes `Registered::unregister` takes it away and
  the instance goes. A pack whose component lacks what its rows name is refused with a
  notification, not registered.
- **The names' rule** (`weep_pack::claims`). A pack from outside names its test runners
  and build tool `<id>:<name>` with its own id ("the test runner `x` is not named
  `<id>:<name>`", `own_part`); bundled packs keep native names. Once the component is
  loaded, `code_problems` refuses a runner whose `<name>` is not one of its dialects and a
  build tool with no `build-tool` export: in `--check-pack`, the Plugins tab's check, an
  install (`install::install_checked` with `pack_host::check_full`) and the seams' start.
- **One wording.** `Capabilities::grants` gives the Plugins tab's sentences (a line per
  capability, `Grant { words, warn }`, a shell or interpreter warned); the tab's
  `capability_words` maps it (adding "Nothing: it is data only"), `--check-pack` prints it.

Left of the join: the sample pack's `tap` is not behind the seams in the app (it has no
`languages.toml` naming it). Built since (2026-12-20, "What is live"): every root of a
workspace given to its packs, the seams' calls given their workspace's roots, `widens` applied
through `packs-granted.json`, a missing program said as a missing server is.

## Step 5: status

Built on branch `lane/pack-ui` (2026-12-19): what a pack shows, as data that WEEP draws with
its own pieces. A pack never paints.

### The world's second version, `weep:pack@0.2.0`

- **Beside 0.1.0, not over it.** `crates/weep-plugin/wit/pack.wit` is now package
  `weep:pack@0.2.0`; 0.1.0's file moved unchanged to `wit/deps/pack-0.1.0/pack.wit`. The
  0.2.0 world `include`s 0.1.0's, so its old interfaces keep their 0.1.0 names
  (`weep:pack/actions@0.1.0`, ...): a 0.2.0 pack imports and exports those as a 0.1.0 one
  does, and adds the new ones under 0.2.0. The host's linker holds both, so a 0.1.0
  component loads as it did (`tests/guest-0.1.0.wasm`, the test guest as 0.1.0 built it, is
  loaded and run by `a_0_1_0_pack_loads_unchanged`). `weep_plugin::WORLDS` is both;
  `WORLD` the newest. With two versions of the package in one resolve, wit-bindgen names the
  modules `pack0_1_0` and `pack0_2_0` (a guest's `use exports::weep::pack0_1_0::actions`).
- **New imports.** `settings.get(key)`: the value of `<pack-id>.<key>` as JSON text, the
  workspace's settings over the user's, else the page's default; none for a key its page
  does not have. `shown.changed(surface)` (`tool`, `status`, `code-vision`): heard from an
  action's `run` or `resume` alone (a call that answers what is shown cannot ask to be
  asked again); `shown.chosen()`: the key of the row, item or entry whose action runs.
- **New exports**, each a `parts` entry (`CodePart::{Tool, Status, Settings, CodeVision,
  Goto}`, `CodePart::since` and `in_world`):
  - `tool`: `tools()` (at most 4: id, title, an icon of a fixed set of WEEP's) and
    `model(id, context)`: rows in tree order, each naming its parent's index (text,
    secondary text, a kind of a fixed set, an optional location, an optional action of the
    pack's own, a key), and Fleet's empty state (title, text, one button running an action).
  - `status.items(context)`: at most 3, text (64 chars), tooltip, an action on a click.
  - `settings-page.schema()`: a JSON schema's subset (an object's `properties`, each a
    boolean, a string, a string with an `enum`, a number or an integer with `minimum` and
    `maximum`, each with `title`, `description` and a `default` it accepts); a key the
    subset does not know refuses the page, as a manifest's does.
  - `code-vision.entries(context)`: at most 200 for the context's document (line, label,
    action, key).
  - `goto.group(context)`: a title and at most 1000 items (text, secondary text, a location
    or an action, a key).
- **Checked by the host** (`weep_plugin::shown`, over `weep_pack::shown`'s plain types, so
  the app draws them with or without the host): texts are cut to one line and a bound, an
  action must be one of the pack's own (`<pack>:<action>` after; another is dropped), a
  location must lie under the workspace's roots once resolved (else it is dropped: no
  capability is needed to open a place, and none can be reached outside), lists capped.
  Every call has the existing budget (20 epochs); an overrun or a trap restarts the instance
  and is said once a session per pack, as an action's (`pack_host::Reported`).
- **Nothing here grants a capability.** A code vision entry or a model about the document
  reads it with `readDocument` as before (without it, `document.read` refuses and the test
  guest's entries are none).

### The app

- **Rule 4** (`pack_shown::shows`): a pack's part shows while the pack is on (enabled by the
  user's own settings), declares the part, and, when its rows add languages, one of them is
  in the workspace; a pack whose rows add no language shows wherever it is on. A pack with a
  tool, status items or code vision that shows is started once the workspace's languages are
  known (`workspace/packs.rs`, beside the seams); a Goto group's pack when Goto opens; a
  settings page's when the pack starts, or when Settings opens.
- **A tool** (`pack_tool.rs`): `Tool::Pack(ix)`, its index among the run's pack tools
  (`pack_shown::tool_index`), in the `+` chooser and Goto's Tools under the pack's title
  (`tool_titles`), below by default (estimate, as TODO and Problems). The view asks for its
  model when first drawn; the workspace asks again on `shown.changed(tool)` and when another
  editor becomes active, for the tools shown once. Rows are the Symbols tool's (chevron box,
  icon box, text at its indents), the secondary text after the text in
  `list.text.secondary` a tree gap on, as the Search tool's file row has its folder. A row's
  icon is one WEEP already draws (`pack_shown::row_icon`): the Problems tool's outlined
  severities, the Tests tool's states, the file tree's folder and file icons. No rows:
  Fleet's empty tool with the pack's words (`EmptyState`, its strings kept once per
  distinct text for the run, at most 4096, `pack_shown::kept`). Enter or a double click runs
  the row's action (its key chosen), else opens its place, else folds it; Fleet's list keys.
  The tui skin: the Symbols tool's tui rows, the kind's glyph (a folder only its chevron).
- **Status items**: after WEEP's own at the status bar's right end, the text, its tooltip,
  a click running its action; as segments after a `│` in the tui skin. Asked again when
  another editor becomes active and on `shown.changed(status)`.
- **A settings page** (`pack_shown::setting_rows`, `section`): a section titled with the
  pack's name after Fleet's pages in both scopes (`settings_schema::global_sections`,
  `workspace_sections`), a boolean a checkbox with its description, a string a text field, a
  choice a dropdown, a number a number field, each key `<pack-id>.<key>`; the rows, their
  writing and Reset to default are the Settings tool's own. **A workspace may set a pack's
  keys** (its `.weep/settings.json` is read over the user's for them): that is safe because
  no capability is read from settings, a pack's keys reach only that pack (the host hands a
  call only its own page's keys, typed as the page says, a value of the wrong type passed
  over), and enabling a pack stays the user's own settings' alone (`weep.packs.enabled`).
- **Code vision**: the active document's entries, asked when it becomes active, when it is
  saved and on `shown.changed(code-vision)`, laid as lenses at their lines' starts after the
  server's lenses and the author (`Document::set_pack_vision`), moved through edits; a click
  runs the entry's action with its key chosen (`code_vision_clicked`).
- **A Goto group**: asked once each time the Goto list opens; with a query, after WEEP's own
  groups under the pack's title, its items matched as the snapshots' are (by text, else by
  secondary text, `pack_shown::goto_matches`), at most five; Enter runs the item's action,
  else opens its place (Shift in a split).
- `--check-pack` also lists a pack's tools.

### The sample pack and the test guest

`examples/pack` (world 0.2.0, `parts = ["actions", "test-runner", "tool", "status",
"settings"]`, with `"code-vision"` and `"goto"` since the gaps below): the tool "Words" (the active document's words by how often they come, each
opening the line it first comes on; an empty state with a Count Words button), a status item
("37 words", a click counts again) and a settings page (`sample.minLength`,
`sample.ignoreCase`, `sample.sort`). The test guest (`tests/guest`) exports every part and
imports both new interfaces: a tool that is empty until its action fills it and says so,
one whose model never answers, a status item, a page, code vision over Markdown headings, a
Goto group, and checks for `changed` heard only from an action.

### Seen headless (2026-12-19)

`xprobe.py` on displays 190 (Fleet skin) and 191 (tui skin), a debug build through
`WEEP_EXE`, `XPROBE_KEEP_CONFIG=1` over a scratch `WEEP_CONFIG_DIR` holding `packs/sample`
and `packs/test` (the test guest under a manifest with every part), the scene
`tools/fleet-probe/scenes/packs-shown.json` on a workspace with one `notes.md`:

- The editor shows "20 chars" and "17 chars" over the two headings (the test guest's code
  vision, in the lenses' row), the status bar ends "Markdown  37 words  notes.md (0)".
- Ctrl+T, "Words": the bottom panel opens a "Words" tab, its rows "the 4 times", "words 3
  times", ... with the secondary text dimmer, the first selected.
- "Items": Fleet's empty tool, the rows icon, "No items", "Fill the tool to see some", a
  Fill button; in the tui skin `≡`, the words and `[ Fill ]`.
- Its action from Goto's Actions: the rows "a 1 fills" (folder, open), "a/file" (the text
  file's icon), "a/run" (the green check), "b" (the red error outline); the status item now
  "notes.md (1)". Goto's Actions list asked the test guest's never-answering check, and the
  toast "Test guest stopped / the pack ran past its time limit or stopped" showed once.
- Goto, "alpha": a "Test items" group, "alpha file  src" with the text file's icon and
  "alpha action", the query's letters filled.
- Settings, "Shortest": a "Sample" page, "Shortest word" with a number field holding 1 and
  "Words with fewer letters are not counted" under it, counted in both scopes.
- The tui skin drew the same: the Words rows with their secondary text, the tree's
  `▾`, `✓` and `✗`, the status segments, the Goto group, the Sample page's dotted row.

Estimates (`docs/fleet-probe.md`, "What a pack shows"): a pack tool's panel (below), the
secondary text's gap (the tree's icon gap), the status items' place (after WEEP's own).

### Step 5's gaps, closed (branch `lane/pack-ui-gaps`, 2026-12-20)

**The world: `weep:pack@0.2.0` grows in place.** No 0.2.0 pack has left the repository (the
sample and the test guest are its only ones, both rebuilt with it), so the additions go into
0.2.0 rather than a 0.3.0; 0.1.0 is untouched and loads as before
(`a_0_1_0_pack_loads_unchanged`). Once a 0.2.0 pack ships from outside, the next change is a
0.3.0 beside it, as 0.2.0 is beside 0.1.0. What changed:

- `code-vision.marks(context)`: gutter marks, at most 200, each a key, a line, a
  `mark-kind` (`implemented`, `implementing`, `recursive`: WEEP's own marks, an arrow down,
  an arrow up, a loop), a tooltip and an optional action. Asked whenever `entries` is: a pack
  that exports `code-vision` has both halves (an empty list is an answer).
- `tool.tool-model.buttons`: at most 6 `toolbar-button`s (a `button-icon` of a fixed set:
  refresh, run, rerun, stop, debug, filter, add, delete, settings, previous, next; a
  tooltip; an action of the pack's own; enabled or not). In the model, not the tool's info,
  so a pack can grey out Stop when nothing runs. A button of another's action is dropped.
- `goto.item-group.before-query`: the group's first 5 items show when Goto opens.
- `settings-page.schema`: `array` (its `items` one simple type: boolean, string, a string's
  `enum`, number or integer with their bounds) and `object` one level deep (its `properties`
  each a simple type, a key left out allowed, an unknown one not; or
  `additionalProperties`, one simple type for any key). `weep_pack::shown::SettingKind::List`
  and `Map`; `accepts` checks every item. Anything deeper still refuses the page.

**The app:**

- **Gutter marks** (`Document::set_pack_marks`, a `Layer` per pack moved through edits as the
  server's marks are): drawn by the gutter's own pieces (`annotate::mark_look`, the tui
  skin's `↓ ↑ ∞`), one a row, a server's mark first when a row has both, under
  `weep.editor.showGutterMarks` as WEEP's own; the tooltip is the mark's words; a click runs
  the pack's action with the mark's key chosen (`annotations::PackMark`).
- **A tool's toolbar** (`pack_tool.rs`): the Tests tool's title row over the rows, only the
  buttons, at its right; each runs its action with the selected row's key chosen (`shown.chosen`).
  The tui skin: a first row of `[Refresh]`-style words and bracketed glyphs.
- **Type-to-find in a tool's tree**, as the file tree's: a printable key starts or extends
  the query (`pack_shown::find` over the shown rows' text with Goto's matcher), the field at
  the top right (`file_tree::search_field`, now shared), the matched chars marked
  (`file_tree::marked_text`), the selection kept on a match, Up and Down to the previous or
  next match, Backspace, Escape (`TreeEscape` in the `PackTool` context) ends it, as does
  losing the focus; with vim mode's lists `/` starts it.
- **Code vision after an edit settles**: an edit in the active editor asks the packs' code
  vision and marks again 250 ms after the last one (`Workspace::pack_edited`, an edit counter
  as `request_code_vision`'s epoch), unsaved text included; also on activation and save. The
  status items are asked again on the same settle (lane `pack-runtime`, after the merge).
- **List and map settings**: a row with Fleet's "Edit in settings.json" link, as Fleet's own
  list keys have (`files.exclude`, `terminal.profiles`: Fleet's Settings has no form for a
  list's items or a map's pairs), its description under it. In the workspace scope the link
  writes the key with the page's default (`pack_shown::default_of`) where a list key of
  Fleet's gets `[]`.
- **A Goto group before a query**: with an empty query the Goto tab lists "Recent", then each
  pack group that asked, under its title, its first 5 items in its own order (no tier orders
  them: nothing matched; with a query the groups follow WEEP's kinds as before).

`examples/pack` now also exports `code-vision` (over each Markdown heading the words under
it; a mark on each line holding a word of `sample.watched`, a list setting) and `goto` (the
document's words, the five most frequent before a query), and its tool has a Count Again
button. The test guest's model has two buttons (one disabled until filled), its code vision
marks headings (level 1 implemented, deeper implementing), its group asks to show before a
query, and its page has a list and a map, read back through `settings.get`.

Seen headless (`xprobe.py` displays 200, Fleet skin, and 201, tui; scene
`tools/fleet-probe/scenes/packs-gaps.json`, set up as `packs-shown.json`): the marks on
`# Notes`, the TODO line, `## More` and the `fixme` line, "Watched word: todo" under the
pointer; a line typed at the end turned "7 words" over `## More` into "11 words" with no save;
the Words tool's refresh button at its top right, "wor" typed in its tree selecting "words"
with "wor" marked and the field at the right; Goto opened on "Recent", "Words" (five rows) and
"Test items"; Settings' "Watched words" with "Edit in settings.json" and its description. The
tui skin drew the same (`[Refresh]`, `›wor`, `↓`/`↑` in the gutter).

**Left:** a tool's toolbar with words of its own beside the buttons (the
Tests tool's counts); nested lists or maps in a settings page, which still refuse it.

## What is live

Built on branch `lane/pack-runtime` (2026-12-20). A pack enabled, disabled, installed, updated
or removed changes the run at once; nothing waits for the next start.

- **The table is swapped, never changed** (`weep-lang`'s `registry.rs`). A table is immutable
  once made and its rows leaked to `'static`, as before. `weep_lang::replace` makes a new one
  the current one, with the next `generation()`; the old one stays in memory for the run, so a
  `&'static` row anything kept is still whole (a snapshot of its table), and
  `language_ever(id)` finds a row the current table dropped in the newest table that had it
  (`weep-syntax`'s `Language::row` uses it, so a document still open in a disabled pack's
  language draws until it is detected again). What compares rows compares them by id or by
  value, never by address: the one `ptr::eq` there was (`smart/frameworks.rs`' languages
  present) compares ids now, and `present` reads one table for its whole pass. A bundled
  pack's `languages.toml` is read once a run (`bundled_rows`), so a swap leaks only the new
  table's slices: a few tens of KB once per change the user makes.
- **Grammars.** `weep_pack::reload` registers a new grammar, or a changed one in place of
  its old self (`grammars::register_again`: `find` gives the newest; the old one stays for the
  trees that hold it), and compiles nothing for a grammar whose files did not change
  (`grammars::is_current`, by the folder and its files' sizes and times). A disabled pack's
  grammar is given to no file, as its rows are gone.
- **What follows a change** (`crates/weep/src/pack_live.rs`). Each time the settings are
  applied (a switch, the settings file edited by hand) `follow` compares the user's own
  selection and each enabled pack's folder on disk (every file but `data/`, size and time)
  with what the table was made with; when they differ `weep_pack::reload` makes the table
  again, `pack_host::set_loaded` the packs with code, the Plugins tab its rows, and the
  keymap is bound again (a pack's `<id>:<action>` chords). An install or a removal asks at
  once (`reload_now`). Then every workspace (`workspace/packs_live.rs`):
  - a pack with code that went or changed: its instance dropped with its processes, its
    tools' tabs and views, status items, code vision and settings page taken away, and its
    parts leave the seams (`packs_gone_globally`, once for the process); a changed one starts
    again as it is now on its next need, its failures said again;
  - when the rows changed: each document's language detected again
    (`Document::detect_language_again`, which drops what was computed with the old grammar
    as a rename does); every running server whose row went or changed stopped as Smart
    Mode's toggle stops one (`servers_of_rows_gone`), and what was said missing of a row that
    went forgotten; the documents offered to the servers of the new rows; and the index read
    again, which says which languages are here and starts what they bring: the tools that
    wait for a language, the build tools' manifests, toolchains, the frameworks' markers, and
    the packs whose parts are behind the seams or shown (rule 4 holds: a pack enabled live
    shows nothing until a file of its language is here);
  - otherwise the packs with code that now may start do.
  - Said once, in the first window: a pack refused by the new load that was not before, and a
    pack turned off because its new version asks for more ("What was granted" under
    "Capabilities").
- **What is not live:** nothing of the packs. What stays as it was is memory: the old tables,
  grammars and packs-with-code lists stay leaked by design (above), so a long session of many
  switches grows by their size each time; and a process a removed pack's action started is
  killed with its instance, so a switch off stops what it was doing.
- **Seams get the workspace's roots** (`weep_plugin::seams::Roots`). One instance behind the
  seams serves every workspace using the pack (the registries are the process's, by name), so
  the roots go with each call rather than with the instance: each workspace sets its roots
  under its key when it starts using the pack and takes them away when it closes; a runner's
  reader (weep-run's `External::reader_in`, given the run's folder), a build tool's load and
  launch and manifest help's survey and completion each set, under the pack's lock and for
  that call alone, the roots of the workspace whose root holds the call's place (the deepest
  one). A place in no workspace gets none, so `readWorkspace` reads nothing there; budgets
  and confinement are the host's as for any call. A workspace's every root goes to its packs
  (`Workspace::pack_roots`); a workspace has one root today (Fleet's Add Folder to Workspace
  is not built), and the instances and the seams take the list whole.
- **A missing program** a pack lists is looked for when the pack starts (its instance in a
  workspace, or behind the seams): a path as itself, a bare name in its `pack-tools/<id>`
  folder, the toolchain chosen for the workspace and `PATH`. One not found is said once a run
  for the pack, an error notification: "Zig cannot start its programs: no zls in WEEP's
  pack-tools folder, in the chosen toolchain or on PATH", then "Install it with: <line>"; with
  an `into_folder` whose manager is on `PATH`, the link "Install into WEEP's folder" (the
  servers' words) runs it off the main thread, once at a time, and says what it did; the
  pack's processes find the program there from then on (`pack_host.rs`: `missing_programs`,
  `missing_text`, `program_found`, `install_command`, all tested).
- **Seen headless** (2026-12-20, `xprobe.py` on display 211, a debug build through
  `WEEP_EXE`, `XPROBE_KEEP_CONFIG=1` over a scratch `WEEP_CONFIG_DIR` holding `packs/sample`
  and `packs/needs` (the sample's component under a manifest listing `weep-missing-tool` with
  an `[install]`), neither enabled; the scene `tools/fleet-probe/scenes/packs-live.json` on a
  workspace with `notes.md` and `a.zigx`): `a.zigx` opens as "Plain text"; in Plugins,
  "Sample" and Enter: the toast "Sample is on", and back in `notes.md` the status bar ends
  "Markdown  10 words" with no restart; Enter again: the item is gone. "Needs" and Enter: "Needs
  is on" and the error "Needs cannot start its programs: no weep-missing-tool in WEEP's
  pack-tools folder, in the chosen toolchain or on PATH / Install it with: npm install -g
  weep-missing-tool" with the link "Install into WEEP's folder" (not clicked: nothing was
  downloaded). Install from Disk... with the `zigx` data pack's folder: "Installed Zig X 0.1.0 /
  It is off"; "zigx" and Enter: the open `a.zigx`, already open, is detected again and the status
  bar says "JSON" (the row's grammar), coloured, with no restart. `packs-granted.json` held the
  three grants; the settings file `weep.packs.enabled: ["needs", "zigx"]`.
- **Tests.** `weep-lang/tests/swap.rs` (a table swapped and swapped back, old rows whole,
  `language_ever`, `install` refused after), `weep-pack/tests/reload.rs` (a pack with a Wasm
  grammar enabled, loaded again unchanged with nothing compiled, a bundled pack disabled, the
  user's pack disabled, its grammar changed and compiled again, a new version that asks for
  more refused and recorded, enabled again), `granted.rs`, `install.rs`' update in place,
  `manifest.rs`' `[install]`, `weep-plugin`'s `each_seam_call_gets_the_roots_of_its_workspace`
  and `seams::tests`, `pack_live.rs`' key, change and words, `pack_host.rs`' missing
  programs, `plugins_view/rows.rs`' `required_after`.

## Step 6: status

Built on branch `lane/pack-index` (2026-12-20), with weep-site's branch `pack-index`.

### The index's format

`https://weep.cc/packs/index.json`, format 1, its schema `index.schema.json` beside it (in
weep-site, `sites/weep/packs/index.schema.json`):

```json
{ "format": 1,
  "packs": [ { "id": "sample", "name": "Sample", "version": "0.2.0",
               "description": "...", "world": "weep:pack@0.2.0",
               "capabilities": { "readDocument": true },
               "archive": { "url": "https://weep.cc/packs/sample-0.2.0.zip", "size": 87935,
                            "sha256": "7b3d2d21..." },
               "license": "MIT", "source": "https://github.com/RAGTUX-COM/WEEP/tree/main/examples/pack" } ] }
```

`id`, `version`, `world` and `capabilities` are the pack's `pack.toml`'s (`capabilities` its
`[capabilities]` table as JSON, so WEEP words it as it words an installed pack's); `world` is
left out for a pack that is data only. The archive is a `.zip` at an HTTPS address, 1 byte to
64 MB, its SHA-256 in lowercase hex. The order is the ids'; nothing is ranked. A change an
older WEEP would misread is a new `format`, which WEEP refuses saying so; a key added to
format 1 is passed over (the site's schema refuses it until it is added there), except in
`capabilities`, where an unknown key refuses the index: WEEP cannot show what it does not
know a pack asks for.

### The site (weep-site, branch `pack-index`)

- `sites/weep/packs/entries/<id>.json`, one file per pack, added by pull request;
  `hosted/<id>/` for a pack weep.cc serves itself; `README.md` says how an entry is reviewed
  (the pin downloaded and checked, `weep --check-pack` on the archive).
- `tools/packs.mjs`, run by `npm run build` before the vendored `build.mjs` (unchanged): each
  entry against the schema by a validator of the schema's keywords (a keyword it does not
  know is an error, so the schema cannot say more than is checked), one entry per id, the
  file named for it. A hosted pack's folder is zipped reproducibly (entries sorted, stored,
  one fixed date, mode 0644) and the build fails unless the zip's size and SHA-256 are the
  entry's and its `pack.toml`'s id, version, world and capabilities are too. It writes,
  gitignored, `static/packs/` (the index, its schema, the zips) and the listing page
  `/packs/` (each pack's version, what it needs and asks for, its archive, pin, licence and
  source). `npm test` (`tools/packs.test.mjs`) tests the validator, the zip and the words.
- The index holds one pack, the sample (`examples/pack`'s `pack.toml` and `pack.wasm`,
  copied into `hosted/sample/`), 87,935 bytes, SHA-256 `7b3d2d21...4684fa22`.
- The manual's "Writing a pack" (`/docs/packs/`): the folder, `pack.toml`, `languages.toml`,
  grammars, the world's parts, capabilities, `--check-pack`, Install from Disk, getting listed.
  The sidebar has a Packs group, the footer a Packs link; the Settings page no longer says the
  Plugins page is not built.

### The client (`crates/weep-pack-index`, no gpui)

- **The gate.** `Gate::from_user` reads `weep.packs.index.enable` (off by default) and
  `weep.packs.index.url` (empty: `https://weep.cc/packs/index.json`) from the user's own
  settings; the app hands it `AppSettings`' settings, never a workspace's layer
  (`plugins_view::gate_now`). With it off, `listing` returns `Failure::Off` without asking
  or reading the cache, and `install` refuses. An address is HTTPS, or plain HTTP to
  `127.0.0.1`, `localhost` or `[::1]` (tests, a local mirror); archives are held to the same.
  The request is a GET with the user agent `weep/<version>`, nothing else; no account, no
  telemetry.
- **Fetched and kept.** `listing(gate, cache_dir, again, timeout)`: the copy kept in
  `weep/pack-index/index.json` in WEEP's cache folder answers for an hour (`TTL`, estimate)
  without asking; after, or with `again` (the gear's Refresh Index), the address is asked with
  a 10 s limit (`INDEX_TIMEOUT`) and at most 4 MB read; a good answer is kept, a failure
  (the network, a status, a bad index) answers with the kept copy of the same address and
  why (`Origin::Stale`), else fails with why. A copy of another address is never used.
- **Installed.** `install(gate, entry, packs_dir, check, timeout)`, on the user's click: the
  same version of the id installed is refused before anything is downloaded ("the pack zig
  0.2.0 is installed already"). Another version installed is **updated in place** (since the
  merge with `lane/pack-runtime`): the checked archive goes through `weep_pack::install`'s
  update, which replaces the old folder only once the new one passed; the app keeps it on or
  off as it was, or off when the new version asks for more ("What is live"). The archive is
  downloaded (at most its pinned size plus one byte read), its size and then its SHA-256
  compared with the entry's, written as a hidden `.download-*.zip` in `packs/`, and put
  through `install_checked` with the app's check (`pack_host::check_full`) plus one more:
  the staged `pack.toml`'s id, version, world and capabilities must be the entry's, so a
  pack cannot ask for more than the row the user clicked showed. Nothing is left behind
  either way. The pack is installed off.
- `cargo run -p weep-pack-index --example read_index -- <index.json>` reads an index file and
  prints its packs or why it is refused (it read the site's built index: `sample 0.2.0`).

### The Plugins tab

- After "Bundled" and "Installed", an **"Available"** header with its count. With the key
  off, the line "The pack index on weep.cc is off." and the link "Turn it on in Settings",
  which opens the Settings tab at Application › Pack Index (the two keys; the user's scope
  alone, not the workspace's). With it on, the index is read when the tab opens (off the main
  thread; "Reading the index..."), again when the key or the address changes, and by the
  gear's Refresh Index; a failure is a line in the danger colour, an old copy a line saying
  how old and why.
- A row: the generic puzzle, the name over "version · id · size", and at its end Install (a
  secondary button) or what stands in its place: "Installing...", "Installed", "Bundled", or
  "Not for this WEEP" (its world is not one this build speaks); with another version
  installed, Update (since the merge with `lane/pack-runtime`). The search field filters both
  halves by name, id and description; the arrows and Enter go through both (Enter on an
  available row installs it).
- The detail: the head ("version · id · from the index"), Install (primary), what Install
  does ("downloads it, checks its size and SHA-256 against the index, and leaves it off") or
  why there is none ("Version 0.1.0 is installed; remove it first to install 0.2.0"), the
  description, "Asks for" in the installed rows' words (a shell or interpreter warned), "Code"
  (the world, or data only), "Archive" (size, SHA-256, address), "Licence", "Source".
- Install: the workspace downloads and installs off the main thread, leaves the pack off
  (`weep.packs.enabled` cleaned of it), says "Installed Sample 0.2.0 / It is off: turn it on
  in Plugins." (the words were "..., then start WEEP again" before packs went live), and the
  row moves to Installed; Update says "Updated Sample to 0.3.0" and whether it is on; a refusal is an error
  notification with every reason.
- The tui skin: the same rows on one line each, `[ Install ]` as its buttons.
- Fleet's marketplace half could not be measured (Fleet runs offline in the probe), so the
  section takes the installed rows' measured form; the Install button in a row and its place
  are estimates (`docs/fleet-probe.md`, "The Plugins tab").

### Tests

- `weep-pack-index`: the gate (off unless the user's own settings say so; a URL alone does not
  turn it on; a workspace's layer with both keys cannot), the addresses, every rule of the
  format, unknown keys; against a local HTTP server on 127.0.0.1 (`tests/server.rs`): a good
  index fetched, kept (no second request), asked again, another address not answered by the
  copy, the pack installed and nothing left behind, installed again refused with no request;
  a bad entry, format 2, a 500 and HTML refused, the kept copy answering with why; the wrong
  SHA-256, a size too large and too small, and a pack asking for more than its entry, none
  unpacked; a server that never answers timed out; the key off, nothing asked (a copy kept
  from when it was on not read either).
- `plugins_view/available.rs`: what each row offers (Install, Installing, Installed with its
  version, Bundled, a world not spoken), the subtitle and sizes, the search, the facts, the
  old copy's line.
- weep-site: `npm test` and the build's own checks.

### Seen headless

2026-12-20, `xprobe.py` on displays 220 (the key on) and 221 (off), a debug build through
`WEEP_EXE`, `XPROBE_KEEP_CONFIG=1` over a scratch `WEEP_CONFIG_DIR`, the scene
`tools/fleet-probe/scenes/pack-index.json`. The index served by a Python `http.server` on
127.0.0.1:8765: weep-site's built `dist/weep/packs/index.json` with its archives' addresses
turned to that server, plus a data-only `zig` entry asking for `zig` and `sh`; never weep.cc.

- Key on: Ctrl+Shift+K, "Plugins": after Installed 0 and Install from Disk..., "Available 2",
  "Sample / 0.2.0 · sample · 86 KB" with Install at the row's end. The server's log has one
  GET of the index.
- "a" in the field: "Results 9" and "Available 1" (Zig's words have no "a"). "sample": "Results
  0", "Nothing found", "Available 1", the Sample row selected and its detail: "0.2.0 · sample ·
  from the index", Install, the note on what Install does, the description, "Asks for: Read the
  document it is asked about", "Code: A component on weep:pack@0.2.0, run in WEEP's sandbox",
  the archive's size, SHA-256 and address, "Licence MIT", the source.
- Enter: one GET of the zip; the toast "Installed the pack Sample / It is off: turn it on in
  Plugins, then start WEEP again"; "Results 1" holds Sample, unchecked, its folder
  `packs/sample` in the scratch config; the Available row says "Installed". The index was kept
  in the run's `XDG_CACHE_HOME/weep/pack-index/`.
- Key off: "Available 0", "The pack index on weep.cc is off." and the link "Turn it on in
  Settings", which opened the Settings tab with Application's "Pack Index" group in view (the
  check box and the address field under it). No request reached the server and no
  `weep/pack-index` folder was made.

**Left:** a pack's picture of its own (every row the puzzle); signatures
beyond the SHA-256 pin (the index is served over HTTPS from weep.cc, and an entry is reviewed
by pull request); an index of another format.

## Left open

- The world's first version is guesswork until a pack from outside is written against it.
  Mark it experimental in the manual, as scoria does, until two packs not written by WEEP's
  authors use it.
- Languages other than Rust for components: a component toolchain works, unmeasured here.
- Whether `processes` should also cover a debug adapter's or a server's start, or whether those
  stay rows the host starts. Rows for now: they need no code.
- macOS signing: a `.wasm` is data, so nothing to sign. Checked against nothing yet.
