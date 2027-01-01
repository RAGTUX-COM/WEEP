# Go: the pack

Built on 2026-12-22 by five lanes: `lane/go0` (the plan, rung 0 text and rung 1 gopls), then at
once on its tree `lane/go-run` (rungs 2 and 5: the toolchain, Fleet's `go` rows, the `gomod`
build tool and `go.mod` help), `lane/go-test` (rung 3: `go test -json`) and `lane/go-debug` (rung
4: Delve), and last `lane/go-int`, which joined the four trees, wired what only exists once they
meet ("The closing pass") and closed the pack as `docs/roadmap.md`'s "When a phase 2 milestone
ends" asks. A sixth, `lane/go-left` (2026-12-24), closed what "Left" then held ("The leftovers
pass"). The pack stands on **rung 5**, with rung 6's `go generate` icons and two of Fleet's Go
colours. This is the record of the Go pack (`docs/roadmap.md`,
"The packs", entry 6: "GoLand; M. One server, one adapter, JSON from the test runner: the
plainest full climb"): the decisions, each rung as built, what makes the tools show, the
network, what was seen, what is left and what is out. Keep it current: a rung that gains or
drops something says so in its section, in the form of `docs/python.md`.

## Sources

- **No probe of GoLand.** None is on this machine and none was made (no install), so nothing of
  GoLand is taken: no word, default, size, colour or picture. Where an IDE's behaviour is named
  below it is general knowledge and the choice is WEEP's, marked so. Every form is Fleet's where
  Fleet has one, else WEEP's own on the common tools, as the Python pack was built.
- **Fleet 1.48's own data** (`tools/fleet-probe/out/`, read in the main checkout):
  - `documentation.yaml.md`, the plugin `fleet.plugins.go.frontend`: the run.json types **`go`**
    (`buildParams`: "Build flags and a file, a directory, or a list of packages to build";
    `goExecPath`: "Path to go executable"; `runParams`: "Application command line
    parameters") and **`go-test`** (`buildParams`; `goExecPath`; `testRunParams`: "Parameters
    to pass to tests"; `testRunPattern`: "Pattern specifying which tests to run (the -run flag
    of the go test command)"); the settings **`go.imports`** ("Enable on the fly files formatting
    with goimports tool"), **`go.imports.params`** ("Extra arguments to pass to goimports tool")
    and **`go.roots`** ("Additional go roots").
  - `theme-text-attributes.txt` and the themes: nine text-attribute keys of Go's own,
    `comment.buildConstraint.go`, `identifier.methodReceiver.go`, `identifier.package.go`,
    `identifier.typeDeclaration.go`, `identifier.typeReference.go`,
    `identifier.variable.shadowing.go`, `metadata.structTag.arbitraryText.go`,
    `metadata.structTag.key.go`, `metadata.structTag.value.go` (in the dark theme `Neutral_140`,
    `Neutral_140`, `Lime`, `Neutral_140`, `Blue`, `Orange`, `Neutral_100`, `Neutral_140`,
    `Pink`).
  - `icons.txt`: `file-types/go.svg` and `plugin-logos/go-logo.svg` (Fleet's drawings, not
    taken: clean room). `plugins.txt`: `go 5` (five jars).
  - **Not found**: no `go/*` action id (`actions.txt` has none), no file template, no Go key of
    the debugger (Fleet ran Go's debugger through its GoLand backend, which was never on this
    disk), no key for gopls (Fleet ran Go's Smart Mode on that backend, not on a server).
- **Fleet itself**, run headless under `xprobe.py` (display 310, scale 2, 1400 x 1500) on a Go
  module of four files with Smart Mode off (Escape on the Trust dialog): a `.go` file's colours,
  a `go.mod`'s, a `go.work`'s and a `go.sum`'s, the status bar's names and the toolchain's item
  (`docs/fleet-probe.md`, "Go: the colours of a file"). Fleet's status bar read **"Go" and "Go
  go1.26.10 linux/amd64"** for the `.go` file (its toolchain item: `go version`'s words), **"Go
  Modules"** for `go.mod` and for `go.work`, **"Plain Text"** for `go.sum`; its tree and tab
  showed a blue "GO" tile for the `.go` file and the text icon for the three module files.
- **The tools, each run here**: Go 1.26.10 (`go` on `PATH`), gopls v0.22.0 (`gopls` on `PATH`),
  tree-sitter-go 0.25.0, the module files' grammars (below). Every claim below about a tool was
  checked by running it, unless it says "recalled"; the library tests run the real tools where
  they are on `PATH` and skip with a message where not. Delve was not on this machine: what
  this document says of `dlv dap` is recalled, for rung 4's lane to check first.

## What the roadmap's rules already decide

- **Rule 1.** Fleet's run.json types `go` and `go-test` with their fields, and Fleet's keys
  `go.imports`, `go.imports.params`, `go.roots`, are WEEP's; Fleet's names in the status bar
  ("Go", "Go Modules"). What Fleet lacks is WEEP's own under `weep/` and `weep.`.
- **Rule 2.** Tests, Coverage, the build tool's tool, the toolchain's item and manifest help are
  the common tools; the pack fills their slots (the row's names) and names no tool of its own.
- **Rule 3.** Only gopls, Delve over DAP and the `go` command's own output. GoLand's own engine
  (its inspections, refactorings and code generation beyond what gopls sends) is out.
- **Rule 4.** Nothing of Go shows before a `.go` file is in the workspace; gopls starts only
  with Smart Mode on and a Go file or module file open; `go` downloads modules and toolchains
  by itself, so every Go process WEEP starts runs under an environment that does neither
  ("The network"); a missing gopls is said with its install line and installed into WEEP's
  folder only on the user's click.
- **Rule 5.** No project model: a folder is opened, its modules found by their `go.mod` files.
- **Rule 8.** A bundled pack `go` in `packs/go/` (rows as data).

## Decisions

Each taken here with its reason where the roadmap's rules decide it; marked **for the owner**
where they do not.

1. **One pack, `go`, four rows**: `go` (`.go`), `go.mod`, `go.work` and `go.sum`, each by its
   whole file name, with VS Code's and gopls' ids (rule 1 has no Fleet id for them; VS Code's
   are the ones snippets and gopls' `languageId` go by). `go.mod` and `go.work` are named "Go
   Modules" as Fleet's status bar names both; `go.sum`, which Fleet shows as "Plain Text", is
   "Go Checksums" (WEEP's own words, an estimate).
2. **A module file alone makes only its own row present.** A folder of `go.mod`, `go.sum` and
   `go.work` with no `.go` file shows them as text with colours, and brings no toolchain item,
   tool, run icon, adapter or process: the next rungs' tools hang on the `go` row, which only a
   `.go` file makes present (rule 4; the Python pack's `manifest_alone = false` reached by rows
   of their own here, so no field is needed). gopls is the module rows' server too, so a
   `go.mod` opened with Smart Mode on starts it (its diagnostics, hover and code lenses on a
   `require`): the user opened the file.
3. **The grammars.** tree-sitter-go 0.25.0 from crates.io (MIT, tree-sitter's own: kept with
   the language, generics and `for range` over a function parse clean); for the module files
   none is published in a form WEEP's tree-sitter 0.27 takes, so the three generated parsers are
   vendored in `crates/tree-sitter-go-modules`: camdencheek/tree-sitter-go-mod at 2e88687 (MIT,
   Go 1.24's `tool` and 1.25's `ignore`; no `godebug`), tree-sitter-grammars/tree-sitter-go-sum
   1.0.0 (MIT), omertuc/tree-sitter-go-work 949a8a4 (MIT; `go`, `use`, `replace`, no `toolchain`
   or `godebug`). Each with its LICENSE; all three small (210 KB of generated C together), so
   none needed the compact tables the C# grammars took. Bundled grammars stay native
   (`docs/plugins.md`, step 2). **Checked again on 2026-12-24** (both repositories cloned):
   2e88687 is still tree-sitter-go-mod's newest commit and 949a8a4 tree-sitter-go-work's (its
   last, of 2022); neither default branch parses `godebug`, and go-work's has no `toolchain`.
   `godebug` for `go.mod` exists only as tree-sitter-go-mod's unmerged pull request 29
   (6ac28ce, 2026-11-17, which also changes strings, identifiers and file paths and regenerates
   the parser). So the vendored parsers stay where they are: there is no newer upstream commit
   to move to, and taking an unmerged request, or generating a parser from a grammar WEEP
   patched, would make WEEP the keeper of a fork (**for the owner** if that is wanted; a
   `godebug` or a `go.work`'s `toolchain` line stays an error node, unsaid, its colours off).
4. **Colours: Fleet's text highlighting, as measured.** Fleet without its backend paints by
   place: every type where used in the keyword's colour, declarations and calls in the text's
   (`docs/fleet-probe.md`, "Go: the colours of a file"). WEEP's query does the same. Fleet's
   nine Go keys are its backend's semantic colours; of them the query uses
   `metadata.structTag.key.go` (a struct tag, the colour Fleet showed); the others wait for
   gopls' semantic tokens (decision 9).
5. **Syntax errors**: Go's are problems (no preprocessor; a build constraint is a comment),
   the module files' are not (their grammars lag the `go` command; gopls says what is wrong in
   a `go.mod`).
6. **gopls, one a workspace** (`roots = "workspace"`, root markers `go.work` then `go.mod` for
   the record). Since v0.15 gopls finds every module below its folder by itself (a `go.work`,
   else a view per `go.mod`) and shares one cache among them; tested: one gopls on a workspace
   holding two modules and no `go.work` checks a file of each
   (`one_gopls_serves_every_module_below_the_workspace`). A process per module would load the
   standard library once each.
7. **Where gopls is found**: the user's own program key none (Fleet has none); WEEP's folder
   `servers/gopls` first (where the click installs it), then `PATH`, then where `go install`
   puts programs by itself: `$GOBIN`, each `$GOPATH` entry's `bin`, `~/go/bin` (a new row field,
   `program_folders`, environment variables and `~` expanded, nothing run; a `GOBIN` set with
   `go env -w` lives in Go's own configuration file and is not read). Rung 2 adds the chosen
   Go's own `bin` before them (the row's `toolchain = "go"`).
8. **Installed on a click through `go`, the fourth manager** (after npm, uv and `dotnet`, as
   `docs/csharp.md` decision 9 added the third): `go install golang.org/x/tools/gopls@latest`
   run in WEEP's folder for the row with `GOBIN` set to it, `GOTOOLCHAIN=local` (a Go too old
   for gopls fails and says which it needs, rather than fetching one), the user's `GOFLAGS`
   taken away and `GOWORK=off`. It fetches gopls' modules from the module proxy: the one
   process WEEP lets reach it, on the click. The line shown is the same command. `@latest` is
   gopls' own release channel; a pin would age with WEEP (**for the owner** if a pin is wanted).
9. **gopls' settings**: Fleet has no key for gopls, and its `go.imports` names goimports, which
   gopls does not run; so the user's `weep.gopls.*` are gopls' own settings by their names
   (`weep.gopls.hints.parameterNames`, `weep.gopls.gofumpt`, `weep.gopls.staticcheck`), asked
   for as the section `gopls` and also sent as `initializationOptions` (gopls declares semantic
   tokens only when `semanticTokens` is on at the start). Semantic tokens stay off by default
   (gopls' default), so the colours are rung 0's, measured; on, gopls' tokens paint through the
   common mapping. The row's defaults turn gopls' two vulnerability code lenses off
   (`codelenses.run_govulncheck`, `codelenses.vulncheck`: their click fetches the Go
   vulnerability database; seen on `go.mod` before, "Run govulncheck"). A workspace's settings
   file may not set `weep.gopls.env`, `weep.gopls.buildFlags`, `weep.gopls.vulncheck` or
   `weep.gopls.codelenses` (`servers::USER_ONLY`): an `env` names a module proxy or a
   `GOFLAGS=-toolexec`, a build flag a `-toolexec`, the vulnerability check and lenses fetch
   their database.
10. **Formatting is gopls'** (gofmt's form: tabs whatever the editor's options, tested). Imports
    organised on reformat and on a save that reformats: only where Fleet's `go.imports` says
    so, built by the leftovers pass (2026-12-24, "The leftovers pass": an "On reformat" row
    whose mode is a boolean key). Fleet's default for the key was not seen; WEEP's is off (an
    estimate, **for the owner**: the text then changes beyond gofmt's form only when asked).
11. **Enter after `case …:` and `default:`** goes one level in (gofmt puts a clause's body
    there; an estimate of the IDEs' Go editor, Fleet's unprobed); the brackets' rule is the
    indenter's, as for every language.
12. **What may fetch** (the lead's decision of 2026-12-22 for the three Go lanes, open to the
    owner's change; the first lane left it for the owner): what WEEP starts by itself (gopls,
    the toolchain's questions, `go list` for the tree, test discovery) runs under
    `GOPROXY=off` and `GOTOOLCHAIN=local` and so fetches nothing; what the user starts by a
    click (a run, a test run, a debug session, `go mod tidy`, `go get`) keeps the user's own Go
    environment (`GOPROXY`, `GOFLAGS`) but still `GOTOOLCHAIN=local`, as cargo's and npm's
    runs keep theirs: the click is the asking, and `go` then fetches only what `go.sum` already
    names unless the command is one that changes it. Rungs 2 and 5 built it so
    (`weep_run::go::environment`, `weep_gomod::project::go_row`, the kind's own variables);
    the closing pass made it one function, `weep_toolchain::go::user_environment`, which the
    runs, the test runs, coverage, the build tool's rows and Delve's sessions all take.
    **Marked for the owner**: the decision is the lead's, not the owner's.

### For the owner

Choices the lanes made where the documents did not decide. The owner confirmed each as built on
2026-12-22 (decision 12 with them), so the two lookup orders stay as they are:

- **gopls and Delve are installed `@latest`** (`go install golang.org/x/tools/gopls@latest`,
  `go install github.com/go-delve/delve/cmd/dlv@latest`), not pinned to a version WEEP was
  tested with (gopls v0.22.0, Delve 1.26.3): `@latest` is each tool's own release channel; a pin
  would age with WEEP and need bumping.
- **The order of the places a program is looked for differs between the two**: gopls is found
  in WEEP's own folder first, then `PATH`, then `$GOBIN`, `$GOPATH/bin`, `~/go/bin` (decision 7,
  rung 1's lane); Delve on `PATH` first, then those folders, then WEEP's own folder (rung 4's
  lane: the user's own `dlv` wins).
- **`go env` is never run**: WEEP reads Go's settings from the environment and from Go's own
  `env` file (`weep_toolchain::go::toolchain::setting`), not by running `go env`, so a value
  only `go env` computes (a default `GOPATH` other than `~/go`) is not seen; the probe runs
  `go version` alone.
- **The noun "SDK"** in the toolchain's selector ("Select Go SDK...", "Add Go SDK...") is the
  JetBrains IDEs' word, an estimate (Fleet's own Go selector was not seen); the status item's
  words ("Go go1.26.10 linux/amd64") are Fleet's, seen.
- **Decision 12** (what a click may fetch), above.

## Rungs

| Rung | What | Library (no gpui) | App side | State |
|---|---|---|---|---|
| 0 Text | Go, `go.mod`, `go.work`, `go.sum`: highlighting on Fleet's keys, folds, symbols, brackets, comment marks, `complete-statement`, Enter after a clause, the interfaces' marks, the icon | `weep-syntax` (`go.rs`, `tests/go.rs`), `tree-sitter-go-modules` | `assets.rs`, `skin.rs`, `list_popup.rs` | Built 2026-12-22; colours measured against Fleet |
| 1 Smart | gopls on Go files and the module files; installed on a click | `weep-lang` (rows, `program_folders`), `weep-lsp` (`servers.rs`: the `go` manager, the program folders, `USER_ONLY`; `go.rs` against the real gopls), `weep-toolchain` (`go.rs`: the environment) | none (the rows' seams) | Built and tested against gopls v0.22.0 |
| 2 Run | The Go toolchain as a kind; Fleet's `go` rows; run icons on `func main`; rows offered per main package | `weep-toolchain` (`go/toolchain.rs`), `weep-run` (`go.rs`: the one reader of `buildParams`), `weep-syntax` (`entry.rs`) | `pack.rs`' seams, `workspace/toolchains.rs`' tooltip | Built 2026-12-22 (`lane/go-run`), tested against Go 1.26.10; seen in both skins |
| 3 Test | `go test -json` in the Tests tool, subtests as containers; the gutter's icons; rows offered; coverage | `weep-run` (`go_test.rs`, `testing/go`, `testing/tree.rs`' `within`), `weep-syntax` (`gotests.rs`) | `pack.rs`' `offered_runs`, `test_tool.rs`' folding test | Built 2026-12-22 (`lane/go-test`), tested against Go 1.26.10; coverage through `gomod` since the closing pass; seen in both skins |
| 4 Debug | `dlv dap`: launch of a package, its tests or a built program; a test from the Tests tool and the gutter; attach by pid and to a headless Delve; goroutines, paged containers, Delve's filters | `weep-dap` (`go.rs`, `paging.rs`, `tests/go.rs`) | `go_debug.rs`, `pack.rs`' `debug_start`, `workspace/debug_go.rs` | Built 2026-12-22 (`lane/go-debug`) against Delve 1.26.3; rows reach it since the closing pass; seen in both skins |
| 5 Build | `go.mod` and `go.work` in the build tool's tool; `go build` and `go vet` lines in Problems; `go.mod` help over the module proxy | `weep-gomod` (`modfile`, `project`, the help, `TEXT_LINES`), `weep-cargo` (`build::TextLines`) | `pack.rs`' seams, the lookups row | Built 2026-12-22 (`lane/go-run`), tested against Go 1.26.10; the help's offline parts tested, not seen |
| 6 GoLand's own | `go generate` as run icons on `//go:generate` lines; the build constraint's and a struct tag's value's colours in Fleet's keys | `weep-run` (`go.rs`: `generate_lines`, `generate_row`), `weep-syntax` (`go.rs`: `marks`) | `pack.rs`' `line_places`, `workspace/main_icons.rs` | These built 2026-12-24 (`lane/go-left`), tested against Go 1.26.10; the other candidates not built |

Each rung ends as the roadmap's "When a phase 2 milestone ends" asks: a gpui-free library
tested against the real tool, each id in `docs/weep-ids.md`, each constant an estimate in
`docs/fleet-probe.md`, the surfaces seen in both skins, the quiet test.

### Rung 0: text

Built 2026-12-22. The bundled pack `go` (`packs/go`) with four rows and one server
(decisions 1 to 5).

**Colours** (`weep-syntax`'s `go.rs`, WEEP's own queries on the grammars' nodes, not the stock
ones): measured against Fleet on `SHAPES` in `crates/weep-syntax/tests/go.rs` (the probe's file,
84 lines), which asserts every byte of each token in the table of `docs/fleet-probe.md`. The
words of the language and Fleet's predeclared names (`true`, `false`, `nil`, `iota`, a builtin
where called) are keywords; a type where used is the keyword's colour too (`int`, `error`,
`*Square`, `T`, `fmt.Stringer` whole); a type's and a type parameter's name where declared, and
every other name, are the text's; a constant where declared is `identifier.constant`; strings,
runes and raw strings `string` (their escapes and `%v` too); numbers `number`; a struct tag
`metadata.structTag.key.go`, its first value in `metadata.structTag.value.go` (2026-12-24).
`go.mod`: the directives' words keywords, the module's own
path `identifier.type`, other paths strings, versions numbers. Estimates (Fleet's lexer lacks
them or showed plain text): `toolchain`, `tool`, `ignore` and `go.work`'s `use` as keywords;
`go.sum`'s paths strings, versions numbers, `h1` a keyword. Two places where WEEP's colours
differed from Fleet's, since a query takes whole nodes and both are one node, were closed on
2026-12-24 by spans laid inside the node from the tree (`weep_syntax`'s `go::marks`, over the
query's spans in `Highlighter::highlight_tree`; the tests hold them the same over any range):
the build constraint's `go:build` is Fleet's `comment.buildConstraint.go` (the text's colour,
as Fleet showed it; the `//` and the condition the comment's), for a comment that starts its
line with `//go:build` and a blank; a raw string's struct tag has its first value (`"side"`)
in Fleet's `metadata.structTag.value.go` (pink, as Fleet showed it), the rest the tag's key
colour, as Fleet showed the backquotes and the later pairs. **One difference is left**: Fleet
showed the first key `json:` in violet, which is the colour of none of its Go keys
(`metadata.structTag.key.go` is the text's colour in all three themes), so WEEP guesses no
key for it and it stays the tag's.

**Symbols** (every kind an estimate: Fleet's Symbols tool was not seen on Go): functions with
their type parameters, parameters and results; a struct type a struct with its fields (an
embedded one by its type's name), an interface a trait (the interface's icon) with its methods,
any other named type a type; a method a method whose container is its receiver's type, laid in
the Symbols tool under that struct after its fields (C++'s outside-defined methods' seam,
`symbols::outline`); `const` names constants, `var` names at the file's level variables. A
function's own names are not listed. The module files list nothing.

**Folds**: braces, parentheses and brackets over several rows (an `import (…)` group, a
`const (…)` group, a call's arguments), `/* */` comments, and a module file's directive blocks
(`require (` … `)`). **Brackets**, comment toggles (`//`, `/* */`; `//` in the module files,
none in `go.sum`), the comments and strings the spellchecker and the TODO tool read.

**`complete-statement`** in Go's form (IntelliJ's, an estimate): strings and brackets closed;
a head (`if`, `for`, `switch`, `select`, `func`, `else`, `type … struct`, `type … interface`)
without its `{` gets ` {`, an indented line and `}`; a list's item (a call's argument, a
composite literal's element, a parameter) its `,`, as gofmt wants before a closer on its own
line; nothing ends a statement; a line ending in `{` or a group's `(` (`import (`) opens a line
inside.

**The interfaces' marks** (`relations.rs`, `SuperVia::Supertypes`): an interface is a type
others implement and its methods its members; every method with a receiver is inheriting, its
container the receiver's type, where gopls' type hierarchy is asked (gopls v0.22 answers
`typeHierarchy/supertypes` with the interfaces a type meets, tested). Go's interfaces are met
implicitly, so the marks show only what gopls finds.

**Icon**: WEEP's own outline "Go", `weep/file-go` (a G and an o; no Fleet or GoLand drawing,
and the expui set has none); the module files the text icon, as Fleet shows them. The tui
skin's `G` in blue. Snippets go by VS Code's id `go`, which `weep_settings`' list already had.

### Rung 1: gopls

Built 2026-12-22 (decisions 6 to 10). The row: `packs/go/languages.toml`, `gopls`. Checked
against gopls v0.22.0 and Go 1.26.10 in `crates/weep-lsp/src/go.rs`, four tests, each on a
module made in a temporary folder with every Go folder of the run there (`HOME`,
`XDG_CACHE_HOME`, `XDG_CONFIG_HOME`, `GOPATH`, `GOCACHE`, `GOMODCACHE`, `GOENV=off`), gopls
started from its row as the app starts it (the `go` environment on its command):

| Request | What the real gopls answered |
|---|---|
| Diagnostics (push) | `cannot use "x" (untyped string constant) as int value in variable declaration`, an error at its line; `undefined: strings` |
| `textDocument/completion` | `Println` after `fmt.` |
| `textDocument/hover` | `func total(shapes []Shape) float64` |
| `textDocument/definition` | the function's line |
| `textDocument/implementation` | the struct implementing the interface |
| `textDocument/references` | declaration and call, two |
| `textDocument/rename` | both places |
| `textDocument/codeAction` | the quick fix adding `import "strings"` |
| `textDocument/formatting` | gofmt's form (tabs, though the options asked for spaces) |
| `textDocument/inlayHint` | a parameter's name and a variable's type, with `weep.gopls.hints` set |
| `textDocument/semanticTokens/full` | tokens, with `weep.gopls.semanticTokens` on (the capability is declared only then) |
| `textDocument/codeLens` on `go.mod` | `gopls.tidy` among them, no vulnerability lens (the row's defaults); on screen "Reset go.mod diagnostics", "Run go mod tidy" |
| Call hierarchy | `total`'s caller `main` |
| Type hierarchy | the struct's supertypes hold the interface; since 2026-12-24 the interface's subtypes the struct, `null` where there is none, an error on a method's name ("not a type name"), and the marks both ways; seen in the Hierarchy tool and the gutter in both skins |
| `go.mod` | an unused requirement said ("example.com/nowhere is not used in this module") |
| A module not in the cache | `could not import example.com/nowhere/pkg (no required module provides package …)`: said, not fetched (the cache holds only the `go` command's lock file) |
| A module asking for a newer Go (`go 1.99`) | `go: go.mod requires go >= 1.99 (running go 1.26.10; GOTOOLCHAIN=local)`; no toolchain fetched |
| Two modules, no `go.work` | one gopls checks a file of each |

Run under `strace -f -e trace=connect`, the four tests' processes (gopls and the `go` commands
it ran) made no `connect` call at all.

Not checked against a running WEEP: the code lenses' commands (`gopls.tidy`,
`gopls.upgrade_dependency`, `gopls.vendor`) are the server's `workspace/executeCommand`s; with
`GOPROXY=off` the two that fetch fail with gopls' words. Rung 5 offers tidy and get as the
build tool's own clicks.

### The files gopls is told of (2026-12-24, `lane/jdt-go-watch`)

**Why.** gopls 0.22.0 watches no file by itself (no inotify watch), and until this lane WEEP told
it of none. A file, a `go.mod` or a `go.work` another program wrote (git, a generator,
`go mod tidy`, WEEP's own row for it too) stayed as gopls had read it, through edits and saves of
other files, until that file itself was opened.

**Built.** `watched_files = true` on the row `gopls` (`docs/csharp.md`, "The files roslyn-ls
watches", has the common way and its cost). It registers `**/*.{mod,work}` and, under each module,
`**/*.{go,mod,sum,work}`, and registers again when a `go.work` changes which those are.

**Measured** with a small client that sends WEEP's capabilities and settings, two small modules,
no network, one run each; the time from the change to the open file's errors being right, the
notification sent at once (in the app WEEP's look comes first, 0.1 to 1 s). gopls itself waits
a second before it checks.

| Another program | Before | After | Processor time |
|---|---|---|---|
| creates, changes or deletes a file | not in 15 s, nor after an edit or a save | 1.0 to 1.1 s | 0.2 to 0.5 s |
| renames one | not tried | 1.1 s, a declaration leads to the new file | 0.5 s |
| changes `go.mod` (a requirement and its `replace`) | not in 15 s, nor after an edit or a save | 1.1 s | 0.6 s |
| breaks `go.mod` | not in 15 s | 1.0 s, the error on the file | 0.1 s |
| creates, changes or deletes a `go.work` | not in 15 s, nor after an edit or a save | 1.1 to 1.4 s | 0.6 to 1.8 s |
| creates, changes, deletes 600 files | not in 15 s | 1.4, 1.1, 1.4 s | 1.2, 0.5, 0.9 s |

inotify watches: none, before and after.

**Looked for as losses:** the errors came once a change, no flicker; a save, now told twice
(`didSave` and the watched file), costs no more; an open file deleted and there again keeps its
help. One found: gopls' `vulncheck` is "Prompt" by its own default, and at a change of the
dependencies it asks "Run govulncheck to check for vulnerabilities?". WEEP shows the question and
offers none of its answers. It came already for a `go.mod` open in an editor (six cards in
one run of the build before the lane) and would have come for closed ones too: the row's
defaults now say `"vulncheck": "Off"`; the user's own `weep.gopls.vulncheck` still decides.

**Tested** against the real server: `gopls_follows_the_files_it_is_told_of` (`weep-lsp`).

**Seen** in the app beside the build before the lane, `main.go` open: in the Fleet skin a file
created, changed, deleted, renamed, `go.mod` and `go.work` changed, `main.go` deleted, back and
typed in; in the tui skin `go.mod` saved in WEEP, `go mod tidy` in a shell, and `git checkout` of
a branch with 400 more files and back (right 1.1 to 1.2 s after it was told).

**Left.** What lies outside the workspace is not followed (`docs/csharp.md`): a `replace` that
leads out of it, the module cache. Not checked: a large module, `go mod tidy` from the Go tool's
own row on a screen, Windows and macOS.

### Rung 2: run

Built 2026-12-22 on the branch `lane/go-run` (on rung 0 and 1's uncommitted base), checked
against Go 1.26.10 (nixpkgs, on `PATH`). The rows: `packs/go/languages.toml`, the `go` row's
`toolchain = "go"` and `run_types = ["go"]`, the `gopls` row's `toolchain = "go"`.

**The kind `go`** (`weep_toolchain::go::toolchain`, the fifth after Rust's, Node.js's,
Python's and the .NET SDK's). A toolchain is a **GOROOT**: a folder with `bin/go` and its
`VERSION` (or `pkg/tool`).

- **Found from files**, nothing run: the `go` on `PATH` (links followed to the folder above its
  `bin`: nixpkgs' `/etc/profiles/per-user/<user>/bin/go` resolves to
  `/nix/store/…-go-1.26.10/share/go`; a `bin/go` that is no GOROOT's, a wrapper, is skipped),
  `GOROOT` when set, the usual folders (`/usr/local/go`, `/usr/lib/go`, Fedora's
  `/usr/lib/golang`; on macOS Homebrew's `/opt/homebrew/opt/go/libexec` and
  `/usr/local/opt/go/libexec`; on Windows `Program Files\Go`), each `~/sdk/go*` (where `go
  install golang.org/dl/goX && goX download` puts a version), the module cache's
  `golang.org/toolchain@v0.0.1-goX.<os>-<arch>` (where a `GOTOOLCHAIN` switch put one; the
  cache from `GOMODCACHE`, else `GOPATH`'s first entry, else `~/go`, read as `go env` reads
  them, below), and Fleet's **`go.roots`** ("Additional go roots", the kind's `list_key`: each
  entry a GOROOT or its `go`). The version and platform come from the root's files:
  `VERSION`'s first line and its one `pkg/tool/<os>_<arch>` folder, so the item reads as `go
  version` does before anything runs. A toolchain's programs are `go` and `gofmt`; under the
  choice its `bin` goes first on `PATH`, and `GOROOT` (the root) and `GOTOOLCHAIN=local` are
  set for every process under the workspace.
- **The pin** (`pinned`): the `go` and `toolchain` lines of the `go.work` in the workspace's
  folder or above it, else of the nearest `go.mod` from the folder up (WEEP's own line reader;
  `toolchain default` names none). Go's version order is the `go` command's: `1.21` (a
  language version) before `1.21rc1` before `1.21.0` (`GoVersion`, tested). The detected
  toolchain is `PATH`'s where it meets both lines; else the one installed at exactly the
  `toolchain` line's version; else the oldest that meets both; else `PATH`'s still, and what
  the workspace asks for (the newer of the two lines, `go1.99` for `go 1.99`) is the
  discovery's **missing** version. `follows_pin = true`: a bare `go` under `GOTOOLCHAIN=local`
  reads no pin, so the detected toolchain is applied while a Go file is in the workspace.
- **The mismatch said**: the status item keeps the toolchain that runs ("Go go1.26.10
  linux/amd64") and its tooltip adds "(go.mod asks for go1.99, which is not installed)"
  (`workspace/toolchains.rs`' `status_words`, for every kind whose pin nothing meets while one
  with a version runs: Node.js's too); the selector has the row "Go go1.99", "not installed
  (go.mod)", whose click says "WEEP installs no toolchain. To install it: go install
  golang.org/dl/go1.99.0@latest && go1.99.0 download" (a language version from 1.21 on is its
  first release, `.0`). Nothing is fetched: a run of such a module fails with the `go`
  command's "go.mod requires go >= 1.99 (running go 1.26.10; GOTOOLCHAIN=local)".
- **The probe** (on Smart Mode or the selector, as every kind's): `<root>/bin/go version` in the
  workspace's root under `weep_toolchain::go::environment()` (`GOTOOLCHAIN=local`,
  `GOPROXY=off`) with a 5 s timeout (an estimate); its words after "go version " are the
  version, then the pin is read again. Checked: in a module whose `go.mod` says `go 1.99`, `go
  version` under `GOTOOLCHAIN=local` answers "go version go1.26.10 linux/amd64" and fetches
  nothing (without it, `GOTOOLCHAIN=auto` would download go1.99). **`go env` is not run**
  (the plan asked for it once): what WEEP needs of Go's settings (`GOPROXY`, `GOPRIVATE`,
  `GONOPROXY`, `GOMODCACHE`, `GOPATH`) is read from the files `go env` itself reads
  (`setting`: the process's variable, else the user's `go/env` file that `go env -w` writes,
  under `GOENV` or the user's configuration folder, else `$GOROOT/go.env`), so no process is
  started for it.
- **The item and the selector**: Fleet's words, seen in Fleet: **"Go go1.26.10 linux/amd64"**;
  the tooltip and the add row "Select Go SDK...", "Add Go SDK..." (estimates: Node's form with
  GoLand's noun for a GOROOT). The selector's rows "Go go1.26.10 linux/amd64" and the `go`
  program's path.
- **gopls runs under the chosen Go** (its row's `toolchain = "go"`): the root's `bin` first on
  `PATH` and `GOROOT`, so its `go list` is that Go's; the row's `environment = "go"` is
  applied after the toolchain's variables (`GOPROXY=off` stays gopls').

**Fleet's `go` type** (`weep_run::go`; the field names and sentences from Fleet 1.48's
`documentation.yaml`):

| Field | Fleet's sentence | WEEP |
|---|---|---|
| `buildParams` | "Build flags and a file, a directory, or a list of packages to build" | Words split as a shell would (`node::split_words`, quotes kept together); read by `split_build` (below); where they name no target (empty, or flags alone) `.` is put after them |
| `goExecPath` | "Path to go executable" | The program; else `go`, which the resolver makes the workspace's toolchain's |
| `runParams` | "Application command line parameters" | Words after the target, the program's own |

The line is `go run <buildParams> <runParams>`, in the row's `workingDir` (else the
workspace's root), with Fleet's variables expanded as every row's. **One reader of
`buildParams`** (the closing pass, `weep_run::go::split_build`), for the run, Delve's launch
(`go_debug.rs`) and the Tests tool's lines: a word starting with `-` is a flag; a flag `go help
build` documents as taking a value (`-C`, `-o`, `-p`, `-asmflags`, `-buildmode`, `-compiler`,
`-covermode`, `-coverpkg`, `-gccgoflags`, `-gcflags`, `-installsuffix`, `-ldflags`, `-mod`,
`-modfile`, `-overlay`, `-pgo`, `-pkgdir`, `-tags`, `-toolexec`; and `-exec`, `go run`'s and `go
test`'s own) takes the next word when written without `=`, so `-tags x` is a flag and its
value, never the target (lane `go-run` had taken `x` for the target); `-buildvcs` takes none
(checked: `go build -buildvcs false .` takes `false` for a package); the first other word, and
every word after `--`, is a target. `go test`'s own value flags (`-run`, `-count`, `-bench`, …)
are added for a `go test` line (`takes_value(word, true)`). **A run is the user's act** (the
lead's decision of 2026-12-22, "Decisions"): it keeps the user's own `GOPROXY` and `GOFLAGS`,
and gets `GOTOOLCHAIN=local` under the row's own `environment`, which wins. Tested with the
real `go` (`the_real_go_runs_the_offered_rows`): each offered row of a workspace of two modules
ran its program, the first with `runParams` `--one 'two three'` reaching it as two words.

**Run icons on `func main`** (`weep_syntax`'s `entry_points`, Go's: a top-level `func main()`
with no parameters, results or type parameters in a file of `package main`; a method named
`main`, a `main` in another package, `func main(a int)` get none; tested). The icon starts the
package's row (`pack::program_launch`, `weep_run::go::launch_of`): run in the module's folder
(the nearest `go.mod` from the file's folder up), `buildParams` the package's folder from
there (`./cmd/app`, `.` for the module's own), so the package's other files build with it; a
file in no module runs alone (`go run hello.go`). It runs; Debug says WEEP has no debugger for
Go yet (rung 4's).

**Rows offered** (`pack::offered_runs`, the .NET pack's seam): one `go` row per main package of
the workspace, written to `run.json` only on Edit. A folder is a main package where a source
file of it (not a test's), not kept out by `//go:build ignore` (or `// +build ignore`), says
`package main` (the first such file read decides; its first 4 KB only); folders the `go`
command skips are skipped (`testdata`, `vendor`, a name starting with `.` or `_`). A row is
named by its folder (the module's last path element for the module's own folder), by its path
relative to the root where two share a name; a run.json `go` row that builds the same folder
(by its `workingDir` and its target, however written) takes its place, and a run.json row of
the same name keeps it.

**`go build`, `go vet`, `go generate`**: Fleet's `go` type runs only `go run`, so these are the
build tool's clicks on a module (rung 5), not run types; one `//go:generate` line is run from
its own icon (rung 6, "The leftovers pass").

**What makes it show** (rule 4, tested in `pack.rs`' `gos_runs_wait_for_a_go_file` and
`a_go_module_brings_nothing_and_its_files_only_text`): the kind's item, the selector, the
offered rows and the icons with a `.go` file in the workspace (the kind's `extensions` are
`go` alone: a `go.mod` brings none); `go version` only once the kind is present and Smart Mode
is on or the selector opens, as every kind's probe.

### Rung 3: tests

Built 2026-12-22 on `lane/go-test` (from rungs 0 and 1, at the same time as `go-run` and
`go-debug`). Checked against Go 1.26.10 on `PATH`, every Go folder of a run in a scratch one,
`GOPROXY=off`; testify v1.10.0 fetched once into the lane's scratch module cache for its
captured run and its live test, behind `WEEP_TEST_GOMODCACHE` (nothing in the tests fetches).

**Fleet's type** (rule 1): `go-test` on Go's row (`run_types`, beside rung 2's `go` and rung 4's `weep.go-attach`),
read by the runner `go-test` (`test_runners`, `packs/go/languages.toml`). Its fields as Fleet's
`documentation.yaml` says them (`weep_run::go_test::test_line`):

| Field | Read as |
|---|---|
| `buildParams` | Build flags and packages (a string split as a shell would, or an array of words), right after `test`; empty: `./...` |
| `testRunPattern` | `-run <pattern>` after them |
| `testRunParams` | After the pattern, split the same way: `go test` takes its own test flags there (`-count=1`, `-v`, `-bench`, `-timeout`; checked) and hands the test binary the rest (checked: an unknown `-bogus` reached the binary, which refused it); `-args` keeps everything after it the binary's |
| `goExecPath` | The program, Fleet's variables expanded; none: the bare `go` (`weep_run::go::PROGRAM`), which the toolchain's resolver makes the chosen Go SDK's, as every run's |

The command: `go test <buildParams | ./...> [-run <testRunPattern>] [<testRunParams>]` in the
row's `workingDir` (else the workspace's root). **The environment** (the lead's decision for
the three Go lanes): a test run is the user's act, so the user's own `GOPROXY` and `GOFLAGS`
stay (a run may fetch what the module needs, as the user's own `go test` would), but
`GOTOOLCHAIN=local` is set (`go_test::run_environment`); the row's own `environment` is laid
over it (a row may say `GOTOOLCHAIN=auto`: written by the user). The **cached mark**: `go test`
answers a package from its cache when nothing changed, and the tree says so in the package's
label ("geo (cached)", seen); `-count=1` in `buildParams` or `testRunParams` runs it again
(the field the user writes it in; WEEP adds no switch of its own).

**The runner** (`weep_run::testing::go`, behind the seam, no language's name in common code):

- **What it follows** (`is_test`): `go test` (a `go-test` row, a `command` row starting it),
  not a listing (`-list`), a compile alone (`-c`), the help, or fuzzing (`-fuzz`, which runs
  until stopped or until it finds something): those stay in a run tab.
- **The plan** adds `-json` after `test`: `test2json`'s events, one JSON object a line on
  standard output (`Action`, `Package`, `Test`, `Elapsed`, `Output`; `ImportPath` and
  `FailedBuild` for builds), read live as the tests end.
- **The tree**: each package a suite (its folder, from its import path and the modules of the
  folder the run was in, `go.work`'s else `go.mod`'s, is what its tests' places are read
  against), under its module's row (the tool leaves out a lone one), labelled by its path in the
  module; each test; **each subtest under the test it ran in, to any depth, a test that is then
  also a container**. The common seam had no such row (the roadmap's left item "a test that is
  also a container (Go's subtests)"): `TestPath::within` names the tests a name may run inside,
  innermost first, and the tree puts the row under the first that is a test of the suite
  (`tree.rs`); its own state, time and output stay its own, its counts include what is inside it,
  a rerun that drops a subtest drops only that row, a test that goes takes its subtests with it.
  The Tests tool folds such a test as a group (`test_tool.rs`, both skins). A subtest whose own
  name holds a `/` (`t.Run("zero/edge")`) is reported as `TestArea/zero/edge` and is shown as
  `zero/edge` under `TestArea` where no `TestArea/zero` ran (seen). Names are `go test`'s
  (`level one` reported `level_one`).
- **Benchmarks** have no `pass` event in `-json` (Go 1.26.10): the `BenchmarkArea-128 \t 100\t
  2.010 ns/op` line is the result (`TestEvent::Bench`, the dialect's unit `ns/op`, `MB/s` as
  MiB/s); a benchmark that only runs others ends with its package. **Examples** run as tests by
  name; a failing one's `got:` and `want:` blocks are its two sides. **Fuzz targets**' seed
  corpus runs as subtests (`FuzzArea/seed#0`, seen) without `-fuzz`.
- **Output** on its test's row: the test's `output` lines without `testing`'s framing (`===
  RUN`, `=== PAUSE`, `=== CONT`, `=== NAME`, `--- PASS:`, `--- FAIL:`, `--- SKIP:`); a skipped
  test's last `file.go:N:` line its reason. The package's own lines (`PASS`, `ok …`, `FAIL …`)
  go to the tool's console.
- **Why it failed** (`testing/go/failures.rs`, the dialect's sides "want" and "got"): a panic
  (its `panic:` lines, its place the first frame of the goroutine's trace outside `runtime.`
  and `testing.`, an absolute path); testify's block as plain text (`Error Trace:`'s first
  place, `Error:` as the message, `expected:` and `actual  :` as the two sides, a string's
  quotes and `\n` taken off for the diff; captured from testify v1.10.0); an example's `got:`
  and `want:`; else the first `file.go:12: message` line (`t.Errorf`, `t.Fatalf`), relative to
  the package's folder, with its deeper lines. `testing`'s own messages have no fixed form, so
  a plain `t.Errorf("got %d, want %d")` gives its place and message and no Show Difference
  (decided on the samples: no guessing at a message's words).
- **A build failure said as one**: a package that did not build (`build-output` lines, then
  `build-fail`, then the package's `fail` with `FailedBuild`) becomes a failed row of its own,
  "(build failed)", under its package: its output the compiler's lines, its place the first of
  them (`broken/b.go:3:23`, against the folder `go test` ran in, so the double click opens the
  line); the lines also go to the console. The other packages run on, so the run's build is not
  failed as a whole. A package that fails outside any test (its `TestMain`, a crash before the
  first test) is a row "(package failed)" with its own output. Where `go` refuses before any
  package (no `go.mod`, a bad flag) the run's build failed and its words are in the console.
- **The places of tests**: the first time a package's top-level test runs, its `_test.go` files
  are read for `func TestX(` (and `Benchmark`, `Example`, `Fuzz`) at a line's start: the test's
  row opens there (`Plan::list` none: `go test -list` names the tests without places). Since
  2026-12-24 the same read finds the subtests written with a literal name (`literal_subtests`,
  a scan of the text that steps over comments, strings and runes and counts brackets, so a
  subtest belongs to the `Run` it is written inside): `TestNested/level_one/level_two` opens
  its own `t.Run("level two", …)` line. A subtest named at run time (a table's row) has no
  place of its own, nor has a literal one written inside such a `Run`; a failed test still
  opens where it failed.
- **Rerun failed**: the failed tests' packages by import path, the source's flags without its
  `-run`, and `-run` of the failed tests, each level anchored and quoted with `regexp`'s
  `QuoteMeta` set and joined by `|` (`^TestArea$/^wrong$|^TestPanics$`; `go test` splits a
  pattern at a top-level `|`, then each side at its `/`s: checked on Go 1.26.10). A test inside
  which another failed test ran is left out (running the inner one runs it). A package that did
  not build makes the rerun take its packages whole. Tested against the real `go`: the build
  fixed, the rerun ran the package's tests and the "(build failed)" row went.
- **Debug one test**: `Runner::debug_one` gives a `go-test` row of the test's package with its
  anchored pattern, which Delve's test mode starts (the closing pass, "The closing pass").

**The gutter** (rule 2; `weep-syntax`'s `gotests` through the common test-calls seam): in a
Go file, the top-level functions `TestX(t *testing.T)`, `BenchmarkX(b *testing.B)`,
`FuzzX(f *testing.F)` and `ExampleX()` (no parameters, no results; not a method, no type
parameters, the char after the prefix not lower case, so `Testable` and `TestMain(m
*testing.M)` are none), and, inside a test or a benchmark, `<x>.Run("name", …)` with a string
literal as its name (a raw string too), nested to any depth; a name built at run time
(`t.Run(tc.name, …)`, a table's rows) has no icon, the run's tree names those. The runner claims
a `_test.go` file of a module inside the workspace (`claims_source`: its folder's nearest
`go.mod`) and makes each icon a `go-test` row in memory: `buildParams` the package
(`./geo`), `workingDir` the module's folder, `testRunPattern` the test's (`^TestNested$/^level_one$/^level_two$`,
the `t.Run` names with their blanks made `_` as `go test` reports them); a benchmark
`-run '^$'` and `-bench=^BenchmarkArea$`; an example and a fuzz target run as tests by name (a
fuzz target's seed corpus). gopls' own `test` code lens is off by default (gopls') and stays so.

**Test rows offered** (the C# pack's `offered_runs` seam, `go_test::offered_test_rows`), from
the file names alone and each module's `go.mod` (no `go list`, nothing started): "All tests in
<module path>" (`./...` in the module's folder) for each module with a `_test.go` file, and
"Tests in <import path>" per package with test files where a module has more than one; `vendor`,
`testdata` and folders starting with `.` or `_` left out as `go` leaves them out of `./...`. A
row run.json has by name, or a `go-test` row of the same folder and packages, is not offered
again. Written into run.json only when the user edits one.

**Coverage** (the common Coverage tool, `weep_run::testing::go::cover`): `go test
-coverprofile=<temporary file> -covermode=atomic -coverpkg=./... <the row's packages, pattern
and flags>` (the user's own `-covermode` or `-coverpkg` kept), in the project's folder, under
the same environment as a run; the profile (`mode:`, then `<import path>/<file>:<line>.<col>,<line>.<col>
<statements> <count>`) is read in the gpui-free crate. A block ends just before its final
position. For example, Go 1.27.3 reports `6.3,7.1` for the missed return in the shapes
test. Only line 6 gets a red stripe. Go 1.26.10 reported `5.20,7.3`, including both
braces, so line 5 also had a missed block. A line with both a hit and a miss is partial.
WEEP adds the counts of identical blocks from different test binaries and ignores empty
ranges and blocks without statements. The table counts lines. The Go log counts statements.
An import path maps to its file through the modules (`go.work`'s, else `go.mod`'s), a file of no
module here is left out. Failing tests still give the lines that ran (the status line says the
tests failed). **What hands it to the tool is the build tool's `Coverer`** (`COVERER`): the
common Coverage tool finds coverage by a row's build tool, and Go's (`gomod`, rung 5) is the
`go-run` lane's; the closing pass set `coverage: Some(weep_run::testing::go::cover::COVERER)`
on `gomod`'s `BuildTool`, and the coverage run's `go` is the chosen Go SDK's
(`weep_toolchain::command`). The lane saw the stripes through a stand-in build tool; the
closing pass saw them through `gomod` ("What was seen").

### Rung 4: debug

Built 2026-12-22 on the lane `go-debug` (uncommitted on the uncommitted base of `go0`), against
Delve 1.26.3 (nixpkgs' `delve`) and Go 1.26.10 on Linux. The plan above it (written with no
Delve on the machine) was checked line by line against the real `dlv`; where Delve differs the
built text says so ("The plan, corrected", at the end).

**The adapter row.** `adapter = "dlv"` on the `go` row (`packs/go/languages.toml`), found by
`weep_dap::find_adapter` (`weep_dap::go::find`): `dlv` on `PATH`, then where `go install` puts
programs (`$GOBIN`, each `$GOPATH` entry's `bin`, `~/go/bin`, read from the environment, nothing
run: the gopls row's `program_folders`, in Delve's own code since an adapter has no server row),
then WEEP's folder `adapters/dlv`. The user's own Delve comes first (gopls' order puts WEEP's
folder first; an adapter the user installed and keeps current is theirs to choose: decision of
the lane). Missing, it is said with its install line, `go install
github.com/go-delve/delve/cmd/dlv@latest`, and a link "Install into WEEP's folder" that runs
that line with `GOBIN=<adapters>/dlv`, `GOTOOLCHAIN=local`, no `GOFLAGS`, `GOWORK=off`
(`weep_toolchain::go::install_environment`, rung 1's) off the main thread
(`workspace/debug_go.rs`; `pack::delve_to_install` decides when it is offered: the row's type
is Delve's, no Delve is found, `go` is on `PATH`).

**How `dlv dap` is spoken to** (`weep_dap::go::start_dlv`, `tree.rs`' `listener`). `dlv dap`
speaks on a socket it listens on, serves one client and ends with that client's session; it
prints `DAP server listening at: <address>` on its stdout (with a colon: `server::announced`
now takes both its form and js-debug's). WEEP starts one per session, in a process group of
its own with the server adapters' watchdog (`server.rs`, `Server::start_listening`), on Unix on
`--listen=unix:<folder>/dap` (Delve takes `unix:`), the folder fresh, mode 0700, under
`XDG_RUNTIME_DIR` (the js-debug socket's folder, `server::socket_folder`): no other user can
reach it and no port is involved. Elsewhere (Windows, or no such folder) on
`--listen=127.0.0.1:0`: the system picks a free port and Delve announces it, so a port in use
cannot happen (a port WEEP picked could be taken between the pick and the bind); Delve's own
`--only-same-user` (on by default) refuses another user's connection. A Delve that does not
announce within the server adapters' 20 s (`server.rs`' `ANNOUNCE_TIMEOUT`) is said ("dlv did
not say where it listens") and killed; one that exits first is said ("dlv ended before it
listened"). The build does not count against it: Delve builds inside `launch`, whose answer
comes when the build ends (2.8 s for the probe's program with a warm cache; a cold cache builds
the standard library with Delve's flags once, some tens of seconds). To the session tree it is
an adapter on its pipes: one session, no children, and its process killed with the session (its
group, so a launched program goes with it). Delve sends no `exited` before 1.27.2 (it does
since, seen on macOS 2026-12-22): its console says "Process N
has exited with status S" after its `terminated` (`Client::gives_exit_code` is false for it).

**What it leaves.** Delve builds a `debug` or `test` launch with `go build -gcflags all=-N -l`
into `__debug_bin<random>` in its own working folder, the workspace, unless the launch names an
`output`; WEEP names `<the session's folder>/__debug_bin` (`go::place_output`), so nothing is
written into the workspace, and the folder (socket and program) is removed with the session
whatever way it ends (Delve removes the program itself on a clean end; a killed Delve could
not). Tested: no `__debug_bin*` in the module after any test, the session's folder gone after
the stop. Delve writes its own `$XDG_CONFIG_HOME/dlv/config.yml` as it starts and Go's telemetry
its local counters (`$XDG_CONFIG_HOME/go/telemetry/local`), as the user's own `dlv` does.

**The environment.** A debug session keeps the user's own Go environment (`GOPROXY`, `GOFLAGS`:
the build is the user's act, as a run's) with `GOTOOLCHAIN=local` (the lead's decision of
2026-12-22 for the three lanes), set on Delve's process and in the launch's `env`, which Delve
sets in its own process before it builds, so `go build`, `go version` (Delve's version check)
and the program all have it; the row's own variables come last and win.

**Launches** (`weep_dap::go::launch`, `Mode`): `debug` (a package folder or a `.go` file, built
by Delve), `test` (a package's tests, `go test -c`, with `-test.run <pattern>`), `exec` (a
built program); `buildFlags` as an array (each flag a word, no shell quoting between), `args`,
`env`, `cwd`, `stopOnEntry`, `hideSystemGoroutines` (off: Delve's default). The program's
output comes as the protocol's `output` events (`outputMode: "remote"`: by default Delve lets
the program write to Delve's own stdout, which nobody shows). A build failure is the compiler's
lines on stderr in the console and the launch refused with Delve's words ("Failed to launch:
Build error: Check the debug console for details.", tested).

**Rows** (`crates/weep/src/go_debug.rs`, reached by the adapter's name through
`pack::debug_start`): Fleet's **`go`** row (`buildParams`, `runParams`, `goExecPath`, and the
common `workingDir`, `environment`, `environmentFile`) is Delve's `debug` of the one package
`buildParams` names (read by rung 2's `weep_run::go::split_build`: its flags to `buildFlags`,
a value flag's next word kept with it, a `-o` dropped, Delve names the program; no package:
the working folder's), `runParams` its `args`, `goExecPath`'s folder first on the
`PATH` Delve builds with. Fleet's **`go-test`** row is Delve's `test` of its package with
`-test.run <testRunPattern>` and `testRunParams` in the test binary's spelling (`-v` →
`-test.v`, `-count=1` → `-test.count=1`; the tests' own flags as they are). A row naming several
packages or a pattern (`./...`) is refused in words: Delve builds one. **`weep.go-attach`**
(WEEP's own type: Fleet's `go` type has no attach form) attaches to a headless Delve at `host`
(default 127.0.0.1) and `port`, with Delve's `substitutePath` (`[{"from": <path here, relative
to the root>, "to": <where it was built>}]`), or to a local process by `processId`, in the form
the Python lane gave its `weep.python-attach`. The closing pass put `go`, `go-test` and
`weep.go-attach` among the `go` row's `run_types`, so the rows reach Delve.

**Attach** by process id (`go::attach_local`, Delve's `local` mode): in the attach dialog
(`debugger/attach-to-process`) a process is offered to Delve when Go is present and its
executable has a `.go.buildinfo` section (every Go program since Go 1.13: `go::is_go_process`
reads `/proc/<pid>/exe`'s ELF section headers, nothing run; a Go program has no name of its
own to filter by, as `python3` or `node` have); any other process goes to lldb-dap as before.
Delve traces with ptrace: under Yama's `ptrace_scope` 1 only a parent may, so a process WEEP
did not start must allow it (`prctl(PR_SET_PTRACER)`, as the test's program does) or the
setting be 0; Delve says why when it cannot. A stop detaches and leaves the program running
(tested). To a headless Delve (`go::attach_remote`, `remote` mode: `dlv debug|exec|attach
--headless --listen=… --accept-multiclient`, which serves DAP and JSON-RPC on one port): a TCP
link and no Delve process of WEEP's (`adapters::first_address`), the paths mapped by
`substitutePath` (tested with a program built in one folder whose sources were moved to
another: the breakpoint set in the new folder stops, the frame names the new path).

**Goroutines as threads.** Delve's `threads` are goroutines, named `* [Go 1] main.main (Thread
4057761)` (the star the selected one); the Debug tool shows the names alone, no `tid=` (Delve's
ids are the goroutine numbers its names carry, `debugger.rs`' `thread_ids`). Delve lists at most
1024 (`maxGoroutines`, fixed in Delve, no launch option) and says so in the console ("Too many
goroutines, only loaded 1024"), the stopped one always among them; a program of ten thousand
goroutines answers `threads` with 1024 in 0.18 s (tested). The Debug tool draws Threads & Frames
as one row element per thread (not a virtual list); with Delve's cap it draws 1024 rows at most
("What was seen").

**Frames**: Delve's `presentationHint` `subtle` on the runtime's frames (`runtime.main`,
`runtime.goexit`, `runtime.gopanic`), which the tool dims. **Stepping**: Delve's own; a build
with `-N -l` has no inlined frames of the user's code, and a step out of a function returns to
the caller's line (tested); stepping out of a runtime frame is Delve's `stepOut`. **The step
that lands in another goroutine**: Delve keeps a `next` on its goroutine; a breakpoint another
goroutine hits meanwhile stops there (the stop names that goroutine, which the tool selects) and
Delve says in the console "Step interrupted by a breakpoint. Use 'Continue' to resume the
original step command." (tested on two goroutines looping over one breakpoint).

**Variables.** Delve's load limits are fixed (`DefaultLoadConfig`: strings to 512 bytes, 64
elements of a slice or pairs of a map, one level; VS Code Go's `dlvLoadConfig` was its old
adapter's and `dlv dap` reads none). A long string shows 512 bytes and `...+N more` in the
variables and watches; evaluated alone in the console or a hover it comes whole up to 4096
bytes. Slices, arrays and maps are paged: WEEP tells Delve alone that it pages
(`supportsVariablePaging`, `protocol::initialize_arguments`), Delve gives each container's
length as `indexedVariables`, and the client (`weep-dap`'s `paging.rs`, no change in the app)
shows a container's named children (Delve's `len()` of a map, `string()` of a `[]byte`) and
then its elements: all of them up to 100, else ranges `[0…99]`, `[100…199]`, … (ranges of
ranges past 10 000), each range asked of Delve as `filter: "indexed"`, `start`, `count` when
opened. Tested: a slice of 1000 as ten ranges, `[900…999]` opened with `[900]` = 900; a map of
300 as `len()` and three ranges of pairs; a slice evaluated in the console pages the same.

**Breakpoints**: conditions, hit counts (`== 3`, Delve's forms) and log points (`total is
{total}`: Delve's own line `> [Go 1]: total is 499500` in the program's output) natively;
function breakpoints by Go's qualified name (`main.square`); data breakpoints are offered by
Delve on Linux and macOS (amd64, arm64) and were not tried. **Exception filters**: Delve's own
two, "Unrecovered Panics" (`unrecovered-panic`) and "Fatal Throws" (`runtime-fatal-throw`), both
on by default, handed to the Breakpoints tool from Delve's `initialize` as every adapter's are
(tested in the library; not seen on screen. The lane that makes filters belong to their adapter
is another branch's; nothing of it here).
A panic stops with reason `exception`, described "panic", `exceptionInfo` giving the message
("runtime error: index out of range [5] with length 0") and the stack.

**The Debugger Console**: Go expressions (`p.X + 40`), function calls (`call square(7)` = 49;
a call that hits a breakpoint stops there instead, Delve's "call stopped"), and Delve's own
commands behind `dlv ` (`dlv help`, `dlv config`), all through `evaluate` in the `repl`
context (Delve has no command escape of its own: WEEP sends the line as it is).

**What makes it show** (rule 4): Delve is found, said missing or started only when a row of
Delve's type is debugged or a Go process is attached to with Go present; nothing runs `dlv`
before (the quiet test, "What was seen"). The link's `go install` is the one fetch, on its
click. A debug session's build is the user's act and may fetch what the module needs under the
user's own `GOPROXY`, as a run's does (rung 2's decision); no toolchain is fetched
(`GOTOOLCHAIN=local`).

**Tested** in `crates/weep-dap/tests/go.rs`, nine tests against the real `dlv dap` (each skips
saying why without `dlv` and `go`; `nix-shell -p delve`), and in the library (`go.rs`,
`paging.rs`, `server.rs`' announcement) and the app (`go_debug.rs`: the rows; `pack.rs`).

**The plan, corrected.** `dlv dap` listens on TCP or a Unix socket (`--listen=unix:`), not TCP
only; it serves one client and exits after it (`--client-addr` also dials a client, unused
here). Delve has exception filters of its own (the plan said none: panics and fatal throws are
filters, not a function breakpoint on `runtime.gopanic`). `dlvLoadConfig` is no option of
`dlv dap`: its limits are fixed and big containers are paged. `showGlobalVariables`,
`dlvFlags` and `weep.dlv.*` were not needed: no setting was added. Child processes: Delve 1.26
has `followExec` for a program's children (implemented for Linux and Windows in its source, not
for macOS); WEEP leaves it off, so a child process is not debugged (not tried).

**macOS and Windows: not seen.** From Delve's documentation and source, not run here: on macOS
Delve debugs through Xcode's `debugserver` (the command line tools must be installed and the
user in the developer group), data breakpoints on amd64 and arm64; on Windows no ptrace rule,
attach by pid as any debugger, data breakpoints not offered (Delve's `initialize` offers them on
Linux and macOS only). WEEP's
side: on Windows `dlv dap` listens on `127.0.0.1:0`, the program built in a folder of the
temporary folder, and no process is offered to Delve in the attach dialog (`is_go_process`
reads only Linux's `/proc`).

### Rung 5: the build tool and `go.mod` help

Built 2026-12-22 on the branch `lane/go-run`, with rung 2. The row: the `go` row's `build_tool
= "gomod"`, `manifests = ["go.mod", "go.work"]`, `manifest_alone = false` (decision 2: a module
file alone brings nothing). The crate `weep-gomod`, the fifth `BuildTool` (after cargo, npm,
CMake and `pyproject`).

**WEEP's own reader of the module files** (`weep_gomod::modfile`), not `go mod edit -json`
(which reads only the file and fetches nothing, checked, but is a process each read): the
`go` command's syntax (a verb and its arguments; `verb (` … `)` blocks; `//` comments; bare,
double-quoted and back-quoted words; `=>`), tolerant of half-typed text, every word with its
chars for the help. A requirement whose comment is `indirect` is indirect; a module's
deprecation is the `go` command's rule (the comment lines right above `module` and its own,
joined, the paragraph starting `Deprecated:`). Checked against the real `go mod edit -json`
and `go work edit -json` on the same files (`the_go_commands_own_reading_agrees`): module,
deprecation, `go`, `toolchain`, every requirement with its `indirect`, every `replace`,
`exclude`, `retract` with its rationale, `tool`, `use`. Go 1.26's JSON has no `godebug` and a
`go.work`'s no `toolchain`; WEEP reads both.

**The tree** (`weep_gomod::project`; the build tool's tool titled "Go", its header "Modules",
the pack's icon `weep/file-go`, the tui glyph `G`: WEEP's words and estimates):

- A `go.work` is the top row (its folder's name, its `go` and `toolchain` lines), its `use`
  modules under it and its own `replace` lines; a `use` folder with no `go.mod` is a note
  under the tree ("go.work uses ./gone, which holds no go.mod"). The workspace covers its
  modules' `go.mod` files; a module below that it does not use is read on its own.
- A module: its path, "go 1.26 · toolchain go1.26.10"; under it **Programs** (its main
  packages, by the rung 2 rule, below its folder and not in a nested module, at most 5000
  source files looked at, an estimate), **Dependencies** (the direct requirements, then
  **Indirect** as a group of its own; a replaced one says "⇒ ../lib" or "⇒ example.com/fork
  v1.0.1", the module's or the workspace's replacement), **Tools** (`tool` lines), **Replaced**,
  **Excluded**, **Retracted** (with its rationale). Groups with nothing are left out.
- "Open Source File" on a module opens its `go.mod`, on a program its file of `package main`,
  on a requirement replaced by a folder that folder's `go.mod`.

**Clicks only** (rule 4: none runs by itself, on save, or on a read): a module's `go build
./...` (its primary), `go vet ./...`, `go generate ./...`, `go mod tidy`, `go mod download`,
`go mod vendor` (with `GOWORK=off`: it refuses to run in a workspace's mode); a requirement's
`go get <path>@latest` (none on one replaced by a folder); a tool's `go tool <path>`; the
workspace's `go work sync` and `go work vendor`; a program's Run, Fleet's `go` row of rung 2.
Each a `command` row of `go` in the module's folder ("go mod tidy (app)"), under the
toolchain's resolver, with the user's own Go environment and `GOTOOLCHAIN=local` (the lead's
decision; `GOPROXY` and `GOFLAGS` untouched: the click is the asking). Its output in a run tab.
Tested with the real `go`, nothing fetched (`GOPROXY=off`, modules requiring only each other):
`go build ./...` and `go vet ./...` of a module, `go build ./...` of the other, `go work sync`,
and the program's row printing what the other module's function returns
(`the_real_go_runs_the_clicks`).

**`go.mod` help** (`weep_gomod::help`, `registry`, `installed`; behind `weep_crates::Helper`,
found by the build tool's name `gomod`, as npm's and PyPI's; lock file `go.sum`, cache folder
`goproxy/` in WEEP's cache):

- **Always, from this machine's files**: a version that is not `v` and three numbers is an
  error; a required version `go.sum` lacks (where there is a `go.sum`) is a warning, "`go mod
  tidy` adds it"; completion of a requirement's version from the module cache's
  `cache/download/<escaped path>/@v/list` (the cache found as `go env` finds it, rung 2's
  `setting`). No "version in use" hint: in a tidy `go.mod` the required version is the one in
  use (the go.sum finding stands for what the machine lacks).
- **Only while `weep.go.registryLookups` is true in the user's own settings** (WEEP's key,
  named as `weep.pypi.registryLookups`; off by default; its Settings row "Look up modules on
  the Go module proxy" shows only where the build tool is present): per required module, the
  proxy's `GET <proxy>/<escaped path>/@v/list`, `@latest`, and the newest version's
  `@v/<version>.mod` (its `retract` lines and its `Deprecated:` comment, read with WEEP's own
  module-file reader). The path and version case-escaped (`!` and the lower case before each
  capital). The proxy is `GOPROXY`'s first entry when it is a URL (split on `,` and `|`);
  `off`, `direct`, `file://` or anything else first means nothing is asked; default
  `https://proxy.golang.org` (Go's own `go.env`). Never for a path `GOPRIVATE` or `GONOPROXY`
  matches (Go's prefix-pattern rule, globs per path element), nor for a requirement the
  `go.mod`, or the `go.work` above it, replaces (by a folder or another module: the hint says
  "replaced by …"), nor for a path whose first element has no dot. Its hints: "latest: vX";
  with lookups on, "not looked up: <reason>" (replaced, private, `GOPROXY=off` or `direct`).
  Its findings: a newer version (the fix "Update version to vX" rewrites the version's chars),
  a retracted version in use with its rationale and the same fix, a deprecated module on its
  path, a module the proxy does not have. Completion: versions newest first, retracted ones
  left out, pre-releases and pseudo-versions only once a `-` is typed, at most 60. "Newest":
  the newest release not retracted and not `+incompatible`, else the newest `+incompatible`,
  else the newest pre-release, else `@latest`'s. Versions ordered as semantic versions
  (`+incompatible` ignored, a pseudo-version a pre-release; WEEP's own comparator). The
  answers are kept in `goproxy/modules/<escaped path>.json` for 30 minutes, an older one used
  when asking fails (estimates, as PyPI's); a request has a 10 s timeout and the user agent
  `weep/<version>`. Go's settings are read when the helper opens.
- Tested offline on texts and a fake module cache in a temporary folder (19 tests in
  `weep-gomod` with the reader's and the project's); the proxy itself only behind
  `WEEP_GO_ONLINE=1`, run once on 2026-12-22 with a scratch home and cache: passed against
  proxy.golang.org.

### The closing pass (`lane/go-int`)

Done 2026-12-22 on the four lanes' trees joined (each file only one lane changed taken whole,
the rest merged three ways on `lane/go0`'s tree; `Cargo.lock` made again by building, no
dependency's version moved). What only exists once the rungs meet:

- **The row** (`packs/go/languages.toml`): the `go` row's `run_types` are `go`, `go-test` and
  `weep.go-attach`, with `toolchain = "go"`, `test_runners`, `adapter = "dlv"`,
  `build_tool = "gomod"` and its manifests; `weep-lang`'s
  `go_and_its_module_files_are_rows_and_gopls_serves_them` and `pack.rs`'
  `a_go_module_brings_nothing_and_its_files_only_text` say so (the module files' rows still
  name nothing).
- **One Go**: rung 3's stand-ins (`go_test::go_program`, `go_on_path`) are gone. A `go-test`
  row starts the bare `weep_run::go::PROGRAM`, which every `Run`'s resolver makes the chosen Go
  SDK's; coverage starts it through `weep_toolchain::command` in the module's folder; Delve's
  launch gets the chosen SDK's variables (its `bin` first on `PATH`, `GOROOT`) under the row's
  own (`go_debug::under_toolchain`), so the `go` Delve builds with is that SDK's; Delve's install
  (`weep_dap::go::install_command(own, root)`) runs the chosen SDK's `go`, else `PATH`'s. The
  three copies of the user-click environment (`GOTOOLCHAIN=local`) are one,
  `weep_toolchain::go::user_environment`.
- **Coverage**: `gomod`'s `BuildTool` hands the Coverage tool rung 3's `COVERER`; the Coverage
  tool shows with a Go file (`Rung::Coverage`, tested).
- **Debug one test** from the Tests tool and the gutter: `GO_TEST.debug_one` returns a
  `go-test` row of the test's package (its import path mapped to its folder through the
  modules), `testRunPattern` the anchored pattern `go_test::test_pattern` makes (the one the
  gutter's rows and Rerun Failed use; `weep_dap::go::test_pattern`, a second copy, is gone), a
  benchmark `-run '^$'` with `-bench`, the run's build flags kept (`-tags`, `-race`) and its
  test flags left out, in the run's folder and variables; the debugger starts it as any
  `go-test` row (Delve's `test` mode). A subtest is its levels anchored
  (`^TestArea$/^wrong$`). A gutter icon's row was already a `go-test` row.
- **`buildParams`** read once (rung 2's section).
- **`go build` and `go vet` in Problems**: a build tool may name the form its steps print
  findings in, `weep_cargo::build::TextLines` (who reports them, the words a line may start
  with, the files' extensions, which commands it reads), no language's name in it; `gomod`'s
  `TEXT_LINES` is `<file>.go:<line>:<col>: <message>` after an optional `vet: `, for `go build`,
  `vet`, `run`, `test` and `install`. `pack::text_messages` gives a run tab the reader of the
  row's build tool, or for a `command` row (the Go tool's rows are) of the first build tool of
  the table whose `reads` takes the step's program and arguments; the Problems tool shows them
  as the tool's (`go`), a server's message on the same line kept in their place.
- **A window closed while attached**: the common close path (`weep_dap::client`'s
  `kill_now`) sends `disconnect` (`terminateDebuggee` false for an attach, true for a launch)
  and waits up to `PART_WAIT` (1.5 s, an estimate) for its answer before killing the adapter,
  unless a stop already asked. Tested against Delve and lldb-dap: an attached program stopped at
  a breakpoint ran on after the close, and died at its next trap without the change
  (`closing_an_attached_session_leaves_the_program_running` in `tests/go.rs` and
  `tests/lldb.rs`, both failing with the call taken out). debugpy, js-debug and the C# adapters
  go through the same code; not tested (debugpy's attach needs gdb and Yama's leave).
- **A range's row** (`[0…99]`, no value and no type) shows its name alone: no trailing `:`
  (`debug_tool::row_text`, common, tested).
- **A `func main` icon debugs**: its menu has Debug since Delve is Go's adapter
  (`pack::program_launch`).

### Joined with the other trees (`all-int`, 2026-12-22)

The Go tree joined with the Python pack's last passes, the databases' steps 16 and 17, the C#
and F# pack's rung 4 and the Markdown link folding:

- **A remote attach needs no `dlv` here**: `weep_dap::link_only` (the Python pack's seam)
  answers Delve's `remote` attach (`go::link_only`), so a `weep.go-attach` row with a `port` is
  neither refused nor offered Delve's install when no `dlv` is on this machine
  (`Workspace::offer_missing_adapter` and `debug_refusal` ask `link_only_debug` first); tested in
  `tests/go.rs`' headless test, which now attaches through the link-only adapter.
- **What reads the tree again**: `gomod`'s `go mod tidy`, `go mod download`, `go mod vendor`,
  `go get` and `go work sync`/`vendor` rows have `Project::reads_again_after`
  (`what_changes_the_modules_reads_them_again`); its choices are kept under `layout.json`'s
  `buildChoicesByTool.gomod` beside the other build tools'.
- **Delve's install** is `weep_dap::install::PackageInstall` (`go::Install` is that type, its
  variables a field of it), one account with debugpy's; the missing adapter's card is shown
  whole (`Notification::show_whole`: the install line is not cut at three lines).
- **The close path** (`client.rs`' `part`) and netcoredbg's process group agree: `disconnect`
  first, then the group killed; a launched program is of the group and dies, an attached one is
  not and runs on (`closing_an_attached_session_leaves_the_program_running` in `tests/dotnet.rs`,
  `closing_an_attached_session_leaves_the_process_running` in `tests/python.rs`).
- **On screen**: the Debug tool's session icon is Go's for `go`, `go-test` and
  `weep.go-attach`, an attach from a row included; the attach dialog's header says "Delve" for a
  Go process where Go is present.

### Rung 6: GoLand's own (two built, the rest candidates)

Built by the leftovers pass (below): `go generate` as run icons on `//go:generate` lines, and
the build constraint's and a struct tag's first value's colours in Fleet's keys. Candidates
still, from general knowledge, each to weigh on its own: struct tags' completion; `go vet` and
staticcheck as the checker (gopls' `staticcheck` setting); a `.http` client, Docker and the
database tools are the common layer's, not Go's.

### The leftovers pass (`lane/go-left`, 2026-12-24)

What "Left" held after the closing pass, taken in the order of its worth. Each was built in the
library first, with a test against the real tools (Go 1.26.10, gopls v0.22.0; every Go folder
in a scratch folder, `GOTOOLCHAIN=local`, `GOPROXY=off`), then in the app, then seen.

- **Imports on reformat** (Fleet's `go.imports`, `go.imports.params`). Common code, no language
  named: a formatter row's mode key may be a boolean (`mode_switch`, `Formatter::mode_of`), its
  glob key may be left out, and a `params_key` names more arguments of which `params` says
  those that are settings of the tool's server (`Formatter::server_params`,
  `pack::server_settings`). The Go pack's row `goimports` is then data: gopls' code action
  `source.organizeImports` after gopls' formatting, on Reformat Code and on a save with
  `editor.formatOnSave`, and goimports' `-local <prefixes>` as gopls' `local` (a
  `weep.gopls.local` of the user's wins). Settings, "On reformat", under "Go": a checkbox
  "Organize imports" and a field "goimports arguments", shown where a `.go` file is. Tested:
  `weep-lsp`'s `gopls_organizes_imports_as_the_on_reformat_row_asks` (an unused import gone, a
  missing one added, the standard library's group first; with `-local` that prefix in a group
  of its own, last), `weep-lang`'s `a_switch_rows_mode_is_a_boolean`, the app's
  `goimports_local_argument_reaches_gopls` and the Settings rows' test against the rows.
- **`go generate` icons.** `weep_run::go::generate_lines` finds a file's directives as `go
  generate` does (a line that starts `//go:generate` and a blank or tab), `generate_row` makes
  the `command` row `go generate -run '^<the line, quoted>$' <file>` in the file's folder under
  `GOTOOLCHAIN=local`; `pack::line_places` hands them to the common run icons beside a
  `func main`'s (`workspace/main_icons.rs`). A `_test.go` file's directives get none: its
  gutter is the tests' (`Document::set_run_icons` holds one set). Tested against the real `go`
  (`the_real_go_generates_one_line`: of two directives only the clicked one runs).
- **A literal subtest's place.** `weep_run::testing::go::literal_subtests` ("Rung 3", the
  places of tests). Tested on text and against the real `go test -json`.
- **Remote attach.** Nothing was open: since the `all-int` join every start asks
  `link_only_debug` first, and `weep_dap::go::link_only` answers for a `port` row, so no local
  `dlv` is looked for, offered or asked. `go_debug.rs`' test now holds it
  (`pack::link_only_adapter` for a remote row, none for a local one). Not seen on a screen
  again in this pass (rung 4's headless attach was).
- **Coverage with no test row.** The common rule: `Project::part_of(file)` (a build tool's
  seam, default none) names the folder of the project's own part the active file lies in;
  `coverage_folder` takes a remembered test row's folder first, then that part, then the
  project's root. `weep-gomod` answers only for a `go.work` (the deepest module holding the
  file). Tested: `a_files_part_of_a_workspace_is_its_module`, the app's
  `coverage_starts_in_its_rows_folder_inside_the_project`.
- **The module files' grammars**: left, with the reason (decision 3).
- **Colours**: the build constraint and a tag's first value ("Rung 0"); the tag's first key's
  violet left, no Fleet key giving it.

**Seen** (Linux, `xprobe.py` displays 280 and 281, scale 2, a `go.work` of three modules, one
with a package that does not build; gopls on `PATH`, no Delve). Fleet skin: the build
constraint's `go:build` in the text's colour and the tags' first values pink, a run icon on
each `//go:generate` line and on `func main`, the icon's menu "Run 'go generate: touch
generated-one.txt'", both lines run each in a tab of its own with its command line (the first
made its file, the second wrote `pills/names.txt` and said so); with `"go.imports": true`
Reformat Code took `"os"` out, put `"strings"` in and laid the module's import in a group of
its own, the icons following the lines; the Settings rows; `TestNested` run from its icon, its
row `level_one` opening line 26 column 9, its `t.Run`; `dep/go.mod` with a real requirement
(`testify v1.9.0`, its module in a scratch module cache): the warning that it is not in
`go.sum` at the line's end with the count in the corner, gopls' lenses over it. Tui skin: the
same colours and icons and the icon's menu; Run with Coverage with `geo/area.go` active and no
test row remembered covered `geo` alone (3 of 10 lines, the failing fixture test said, the
broken package of `app` not in the way); Debug on `func main` with no Delve: the card whole,
its install line and "Install into WEEP's folder"; the Settings row "goimports arguments" on
the grid. Not seen: a save organising imports (Reformat Code's path is the same list of
steps), `-local` on a screen (the library's test), version completion in `go.mod` (the
warning only), the remote attach.

## What makes the tools show

Rule 4, as built (`pack.rs`' `a_go_module_brings_nothing_and_its_files_only_text`,
`gos_runs_wait_for_a_go_file`, `gos_test_rows_wait_for_a_go_file`; `weep-lang`'s
`go_and_its_module_files_are_rows_and_gopls_serves_them`): every name of rungs 2 to 5 is on the
`go` row, which only a `.go` file makes present.

| Thing | Shows or runs when |
|---|---|
| Go's colours, folds, symbols, the icon; the status bar's "Go" | A `.go` file opened |
| The module files' colours and "Go Modules" ("Go Checksums" for `go.sum`) | A `go.mod`, `go.work` or `go.sum` opened; their rows present by themselves bring nothing else |
| gopls | Smart Mode on and a `.go`, `go.mod` or `go.work` file opened; a missing gopls said once a session with its install line and the install link |
| `go` (`go list`, run by gopls) | Only by gopls, under `GOTOOLCHAIN=local` and `GOPROXY=off` |
| The toolchain's item ("Go go1.26.10 linux/amd64"), its selector, the run icons on `func main`, the `go` rows offered per main package | A `.go` file in the workspace (the kind's `extensions` are `go` alone) |
| `go version` (the toolchain's probe) | A `.go` file in the workspace and Smart Mode on, or the selector opened; under `GOTOOLCHAIN=local` and `GOPROXY=off` |
| The Tests tool, the `go-test` rows offered, the gutter's test icons | A `.go` file in the workspace; the icons: a `_test.go` file opened, its tree read, its module's `go.mod` read once, nothing started |
| The build tool's tool "Go" over `go.mod` and `go.work` (read from the files, nothing run), the Coverage tool, the `go.mod` help's Settings row | A `.go` file in the workspace (`manifest_alone = false`) |
| Delve's rows in the Run & Debug popup and the gutter's Debug | A `.go` file in the workspace (Go's `adapter` and `run_types`); a missing Delve said with its install line and link only when a Go row is debugged |
| `go run`, `go test -json`, `go test -coverprofile`, `go build`, `go vet`, `go generate`, `go mod tidy`/`download`/`vendor`, `go get`, `go work sync`/`vendor`, `dlv dap` | Only on the user's click (a row, an icon, Rerun Failed, Run with Coverage, the tool's rows, Debug), under the user's own Go environment with `GOTOOLCHAIN=local` (decision 12) |
| `go install golang.org/x/tools/gopls@latest`, `go install github.com/go-delve/delve/cmd/dlv@latest` | The user's click on the install link (the chosen Go SDK's `go`, else `PATH`'s) |

The leftovers pass's surfaces follow the same rule: the "On reformat" rows of `go.imports` show
where a file their glob takes is in the workspace (`weep_format::present_rows`), and a
`//go:generate` line's icon is in an open `.go` file alone. Nothing of them runs unasked:
organising imports is off until `go.imports` is set, `go generate` runs on its click.

## The network

What of Go reaches the network, and how WEEP keeps it from happening unasked (rule 4):

| What goes out | When | WEEP's guard |
|---|---|---|
| A Go toolchain from the module proxy (`golang.org/toolchain@v0.0.1-go1.N.linux-amd64`) | Any `go` command in a module whose `go.mod` or `go.work` names a newer `go` or `toolchain` than the installed Go, under `GOTOOLCHAIN=auto` (the default) | `GOTOOLCHAIN=local` on every Go process WEEP starts (`weep_toolchain::go::environment`, the row's `environment = "go"`); the install too; rung 2: on a run's and a build tool's click (`weep_run::go::environment`), and on every process under a workspace whose Go toolchain is applied (the kind's own variables). Tested: `go 1.99` is said, nothing fetched; `go version` in such a module under it fetches nothing |
| Modules (`go list`, `go build`, `go test`, `go run` fetch what `go.mod` requires and the cache lacks; `-mod=readonly`, the default, still fetches, it only refuses to edit `go.mod`) | gopls loading a module; any build or run | `GOPROXY=off` on gopls and on the toolchain's probe: a module not in the cache is said missing (tested). Runs, tests and builds are the user's acts: they keep the user's own `GOPROXY` and `GOFLAGS` (decision 12, the lead's; built for runs and the build tool's clicks at rungs 2 and 5). The build tool's tree reads `go.mod` and `go.work` as text and starts no `go` |
| The checksum database (`sum.golang.org`) | With a module fetched | Nothing fetched, nothing checked; `GOSUMDB` is left alone |
| The vulnerability database (`vuln.go.dev`) | gopls' `vulncheck` setting `Imports`, a yes to the question its default `Prompt` asks, or a click on its `run_govulncheck` or `vulncheck` lens | The setting `Off` by the row's defaults (since 2026-12-24), the two lenses off by the row's defaults (tested: not among `go.mod`'s lenses); `weep.gopls.vulncheck` and `weep.gopls.codelenses` from the user's own settings only |
| Go's telemetry | The `go` command and gopls count locally under the user's config folder; nothing is uploaded unless the user ran `gotelemetry on` | Nothing set: local counters only |
| gopls' code lenses `tidy`, `upgrade_dependency` | The user's click on them | Under gopls' `GOPROXY=off` they fail with gopls' words; rung 5 offers `go mod tidy` and `go get <path>@latest` as the build tool's clicks, which may fetch (decision 12) |
| `go install` of gopls | The user's click | The one fetch; into WEEP's folder |
| The module proxy's `@v/list`, `@latest` and the newest `.mod` of each required module (rung 5's `go.mod` help) | A `go.mod` open with `weep.go.registryLookups` true in the user's own settings | Off by default; never for a path `GOPRIVATE` or `GONOPROXY` names, a replaced requirement, a path with no dot in its first element, or with `GOPROXY` `off` or `direct` first; only the proxy `GOPROXY` names |
| A test run, a coverage run (`go test`), a debug session (Delve builds with `go build`), the install of Delve | The user's click (rungs 3 and 4; the install of Delve on its link) | The user's own `GOPROXY` and `GOFLAGS` (decision 12, one function since the closing pass: `weep_toolchain::go::user_environment`); `GOTOOLCHAIN=local`; Delve's install as gopls' (`install_environment`, `GOBIN` WEEP's folder). Seen: with `GOPROXY=off` in the user's environment the install said "module lookup disabled by GOPROXY=off" and fetched nothing |
| A run (`go run`), a build tool's click (`go build`, `vet`, `generate`, `mod tidy`, `mod download`, `mod vendor`, `get`, `tool`, `work sync`, `work vendor`) | The user's click (rungs 2 and 5) | The user's own `GOPROXY` and `GOFLAGS` (decision 12); `GOTOOLCHAIN=local` |

The user's own `weep.gopls.env` (`{"GOPROXY": "https://proxy.golang.org,direct"}`) lets gopls
fetch: gopls lays its `env` setting over its process's environment for the `go` commands it
runs. `GOFLAGS=-mod=mod` is not set anywhere: it would let the `go` command rewrite `go.mod`
and `go.sum` when gopls loads; the tests need nothing of it (their modules require nothing).
No test reaches the network (`GOPROXY=off`, modules that need nothing outside them; checked
under `strace -e connect`).

## Ids

In `docs/weep-ids.md`, "The Go pack". Fleet's, taken as they are: the run.json types `go`
(`buildParams`, `goExecPath`, `runParams`) and `go-test` (`buildParams`, `goExecPath`,
`testRunParams`, `testRunPattern`), the settings `go.imports`, `go.imports.params` and
`go.roots` (the toolchain kind's list key). WEEP's own: the pack id `go`; the row ids `go`,
`go.mod`, `go.work`, `go.sum` (VS Code's) and the grammar names `go`, `gomod`, `gowork`,
`gosum`; the settings `weep.gopls.*` and `weep.go.registryLookups`; the run.json type
`weep.go-attach` (`host`, `port`, `substitutePath`, `processId`); the folders `servers/gopls`,
`adapters/dlv` and the cache `goproxy/`; the icon `weep/file-go`; the capture name `go.tag`;
the program name `__debug_bin` in a session's folder; the rows "(build failed)" and "(package
failed)", the label mark " (cached)" and the offered rows' names; the test-only variable
`WEEP_TEST_GOMODCACHE`. Pack format, no id a user types: the row field
`program_folders`, the manager `go`, the toolchain kind `go`, the test runner `go-test`, the
adapter `dlv`, the build tool `gomod`, the seam's `TestPath::within`, `weep_cargo::build::TextLines`.
No action id was added (the build tool's tool's `weep/build/*` ids are the common tool's).

## What was seen

On Linux under `xprobe.py` (scale 2, 1280 x 800 logical, scratch config, XDG folders,
`HOME`, `GOPATH`, `GOCACHE`, `GOMODCACHE` and a lasting `TMPDIR`), Go 1.26.10, gopls v0.22.0
and Delve 1.26.3 on `PATH`. The lanes' rows are each on its own lane's build; **the closing
pass's** (`lane/go-int`, 2026-12-22, displays 440 and 441) are on the joined tree's release
build, on one fixture workspace `gows`: a `go.work` using `app` (a `package main` with a slice
of 1000 and four goroutines, a printf mistake for `go vet`, `app/broken/b.go` with a type
error) and `geo` (`Area`, an unused function, `area_test.go`: a table test with subtests
`square`, `zero` and a failing `wrong`, `TestNested` with two literal levels).

| Surface | Fleet skin | tui skin | Where |
|---|---|---|---|
| Go's colours on the probe's file, as Fleet's shot; the struct tag in Fleet's key | Seen | Seen | go0 |
| The icons: WEEP's "Go" outline (`G` in the tui), the text icon on the module files | Seen | Seen | go0, go-int |
| gopls' error at the line's end ("cannot use "three" (untyped string constant) as int value in variable declaration"), the corner's count | Seen | Seen (the printf warning at its line's end) | go0, go-int |
| The interfaces' gutter marks; the Symbols tool; `go.mod`'s code lenses | Seen | Seen (Symbols) | go0 |
| The status item "Go go1.26.10 linux/amd64"; the selector "Toolchains" with "Add Go SDK..." | Seen | Seen (the item) | go-run, go-int |
| A run from `func main`: the menu "Run 'app'" and "Debug 'app'", the run tab "go run ." with "total 385" | Seen | Seen | go-int |
| The Go tool: "Modules", `gows go 1.26` over `example.com/gows/app` and `example.com/gows/geo`; a module's menu of six commands | Seen | Seen | go-run, go-int |
| `go vet ./...` from the tool, its tab with `vet: broken/b.go:3:17: …` and `main.go:33:14: fmt.Printf …`; both findings in Problems as the tool's (`go :3:17`, `go :33:14`) with Smart Mode off (with it on, gopls reports the same lines and the build's are left out, as the Problems tool always does) | Seen | Seen | go-int |
| A test run from the gutter's icon on `TestArea` ("Run 'TestArea'", "Debug 'TestArea'"): the Tests tool with `TestArea` folding over `square`, `wrong`, `zero`; "2 failed 2 passed"; the failure's line `area_test.go:17: Area(2, 3) = 6, want 7` | Seen | Seen | go-test, go-int |
| The offered rows "All tests in example.com/gows/geo" and `app` in the Run & Debug popup with no run.json | Seen | Not seen | go-int |
| Coverage through `gomod` (no stand-in): the stripes on `area.go` (`Area`'s lines covered, the `if` partial, its body and `Unused` not), the table `area.go geo 3/8 37.5%`, "Tests failed; the table covers what ran." | Seen | Seen | go-int |
| A `go` row debugged to a stop from `func main` (a breakpoint in `step`): goroutines `[Go 2] runtime.gopark` … `* [Go 22] main.step`, Locals `n`, `big: {[]int} []int len: 1000, cap: 1000, [0,1,4,9,1…`, `big` opened into `[0…99]` … `[900…999]` with no trailing colon | Seen | Seen | go-debug, go-int |
| A test debugged from the Tests tool (`wrong` selected, the tool's debug button): a session "wrong" stopped in `geo.TestArea.func1` with `c.name = "wrong"`, `w 2`, `h 3`, `want 7` (the subtest alone, by its anchored pattern) | Seen | Seen | go-int |
| Attach by pid to a Go program (Delve's `local` mode), 1024 goroutines listed | Seen | Seen | go-debug |
| The missing Delve: "No debug adapter found", "Debugging Go needs Delve (dlv): none on PATH, in GOBIN, GOPATH/bin or ~/go/bin. Install it with: go install github.com/go-delve/delve/cmd/dlv@latest" (cut at three lines) and the link "Install into WEEP's folder"; its click under `GOPROXY=off` said "Delve was not installed: go: github.com/go-delve/delve/cmd/dlv@latest: module lookup disabled by GOPROXY=off" | Seen | Not seen | go-int |
| `go.mod` help (hints, findings, completion) | Tested, not seen | Not seen | go-run |
| The window closed while attached: the program runs on | Tested (Delve, lldb-dap), not seen | Not seen | go-int |
| macOS, Windows | Not seen | Not seen | |

What the closing pass found on the screen and changed: the `func main` icon's menu offered
Run alone (fixed: `pack::program_launch`); a gutter icon's Debug skipped the missing adapter's
install offer (fixed in common code: `Workspace::offer_missing_adapter`, every adapter's);
the `go vet` lines read as "rustc go" (fixed: a build tool's text lines name their tool
alone); coverage in a `go.work` workspace ran in the folder of no module and measured nothing
(fixed: the covered row's folder; "Left" for the rest).

**A module without a Go file** (the Fleet fixture with a `go.mod` naming
`golang.org/x/text` and a `go.sum`, display 450, the closing pass's build under `strace -f -tt
-e trace=execve,connect`): the tree shown for 15 s, then `go.sum` opened for 10 s. The status
bar read "Go Checksums" and "Rust 1.100.0", no Go item, no Go tool. The programs WEEP started:
`git` (82) and `rustc` (2) alone; no `go`, `gopls` or `dlv`; no `connect` outside the machine.

**The quiet test** (2026-12-22): `tools/fleet-probe/quiet.py` on all 58 scenes with WEEP steps,
this tree's release build (b0, displays 440 to 447) against `bfc6518`'s (b1, displays 460 to
467; the `db-rest` lane's build from `git archive bfc6518`, checked equal to it file by file),
8 jobs each, WEEP under `strace -f -e trace=execve`, Go 1.26.10, gopls v0.22.0 and Delve
1.26.3 on `PATH`, scratch `GOPATH`, `GOCACHE`, `GOMODCACHE`, `TMPDIR`, XDG cache and npm cache,
an empty git configuration. Every scene played on both (exit 0 in all 116), 421 shots each.
The programs started, the same on both: `.cargo-wrapped`, `bash`, `cargo`, `clear`,
`dircolors`, `git`, `harper-ls`, `less`, `ps`, `rust-analyzer` and its proc-macro server,
`rustc`, `seq`, `sh`; only one build: none. No `go`, `gopls` or `dlv` in any scene. The
shots compared to the pixel: 391 equal, 30 not, each explained: 3 (`pack-index-*`) the Plugins
page's "Bundled 12" with the Go pack's row against "Bundled 11" (the pack itself); 22 (21
`terminal*` shots, `tabs-weep-tooltip`) the fixture's folder name in a prompt or a tooltip,
`fx/b0-447/…` against `fx/b1-461/…` (the harness gives each build its own folder; two looked
at, the other twenty differ in the same columns); 2 (`smart-weep-parameter-info`,
`splits-weep-undone-left`) the caret's blink; 1 (`run-weep-broken-rs`) `Cargo.lock`'s untracked
mark shown before git's status came back in one build; 2 (`run-weep-clean-click`,
`splits-weep-typed-left`) rust-analyzer's answers (the "4 implementations" lens, semantic
colours) arrived before the shot in one build and not the other. No Fleet shots were on the
machine, so none were compared with Fleet's.

## Left

As of the leftovers pass, 2026-12-24, for the pack as a whole:

- **Formatting and colours.** `go.imports`' default: Fleet's was not seen, WEEP's is off (**for
  the owner**). Of goimports' arguments only `-local` is taken (gopls has no setting for the
  others). gopls' semantic tokens onto Fleet's Go keys (`identifier.package.go` and kin) wait
  for a comparison with Fleet's backend (none on this disk). A struct tag's first key (`json:`)
  is the tag's colour where Fleet showed violet: no Go key of Fleet's themes gives it. The
  module files' grammars mark `godebug` in `go.mod` and `toolchain`/`godebug` in `go.work` (an
  error node, unsaid; that line's colours off): upstream has no newer commit (decision 3, **for
  the owner** whether WEEP keeps a fork). Snippets for the module files (named by file, not by
  extension).
- **Runs.** A `//go:generate` line in a `_test.go` file has no icon (the tests' icons hold that
  gutter). A chosen Go SDK (a `toolchains` entry) not tried on a screen with two Gos installed
  (tested in the library), nor the tooltip of a pin nothing meets.
- **Tests.** A subtest named at run time, and a literal one inside it, opens its test's place.
  Show Difference for plain `t.Errorf`: none (no fixed form); testify's other assertions give
  place and message, not two sides. Fuzzing itself (`-fuzz`) runs in a run tab, with no gutter
  action. A rerun of a subtest whose reported name `go test` escaped beyond blanks is not
  checked.
- **Coverage.** With no test row remembered and no file of a module active, a `go.work`'s run
  still starts in its root, where one module that does not build fails it.
- **Debug.** Delve's data breakpoints, `disassemble` and `readMemory` stand behind the native
  rung, which a workspace of Go alone lacks; not tried. `followExec`, `hideSystemGoroutines`
  and Delve's `goroutineFilters` have no setting. A debug session's run tab keeps its running
  mark while the debuggee is stopped (every adapter's: seen with Delve and lldb-dap; Fleet's
  not recorded, looked for again on 2026-12-24, left as measured).
- **The close path** sends `disconnect` before the kill for every adapter, tested with Delve
  and lldb-dap; debugpy (its attach needs gdb and Yama's leave), js-debug and the .NET
  adapters go through the same code, not tested.
- **`go.mod` help**: the `go.sum` warning was seen on a real requirement; version completion
  and the online lookups (`weep.go.registryLookups`) were not seen on a screen (rung 5's lane
  ran the lookups once against proxy.golang.org).
- **The tui skin**: gopls' error on `b.go` not looked at there (its errors on `main.go` were).
- **macOS and Windows**: nothing run there (`docs/platform-checks.md`, "Go", item 6 for this
  pass).

## Out, and why

- **GoLand's engine** (rule 3): its own inspections, refactorings beyond gopls' code actions
  (Change Signature, Extract Interface as GoLand does them), code generation menus, the
  profiler's views, its database and HTTP tools (the common layer's).
- **Terraform** (the roadmap's line: "until asked for").
- **Downloading a Go** (rule 4): a missing toolchain is said with its install line.
- **`go.sum` as anything but text**: it is the `go` command's to write.
