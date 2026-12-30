# C# and F#: the pack, at its start

Written on 2026-12-20 on the branch `lane/csharp`, before any code; rung 0 built the same day
on `lane/dotnet0` ("Rungs"). This is the start of the
C# and F# pack (`docs/roadmap.md`, "The packs", entry 4), which the roadmap says begins with a
written list of what will be missing. It holds the decisions to take, that list, the rungs
planned, what makes the tools show, the network and what the probe saw that matters to WEEP.
Keep it current: as rungs are built it becomes the pack's record, in the form of
`docs/python.md`.

**The owner took every recommendation on 2026-12-20**: the eleven decisions below and what
makes the tools show. Each point is marked: **Decided (rule N)** where a rule of admission
settles it, **Decided by the owner** where it was this document's recommendation and is now
taken (the reasoning is kept as written), **Not determined** where a check must come first.

## Sources

- **The Rider probe**, outside this repo at `../jetbrains-probe/rider/reports/` (start with
  `00-synthesis.md`). Rider 2026.3.1 (build RD-263.8311.205), 2026-12-20, two lanes: static
  (`01-static.md`: descriptors, bundles and data files of the install, 76 help pages, the open
  tools run on a C# and an F# fixture) and live (`02-live.md`: Rider run under `strace` on a
  hidden display on a five-project solution). Read for behaviour only (rule 6): no word, size,
  colour or picture of Rider is in this repo, and no class, `.dll` or `.exe` of it was opened.
  Where the live lane saw something, it wins.
- **Fleet 1.48's own data** (`tools/fleet-probe/out/`): 26 `dotnet/*` actions
  (`actions.txt`), 8 `dotnet.*` keys (`settings.txt`), 4 run.json types
  (`documentation.yaml.md`). Fleet ran .NET on ReSharper's backend, so its forms are WEEP's
  (rule 1) and its engine is not.
- **The open tools**, run by the probe's static lane from nixpkgs with a scratch home:
  roslyn-ls 5.7.0, csharp-ls 0.24.0, FsAutoComplete 0.83.0, netcoredbg 3.1.3, the .NET SDK
  10.0.404, CSharpier 1.2.6, Fantomas 7.0.3, `ilspycmd` 9.1. Some flags were checked again
  for this document (2026-12-20, `--help` of roslyn-ls, csharp-ls, netcoredbg, FsAutoComplete
  and of `dotnet build`, `run`, `test`, `watch`, `publish`, `pack`, `new`, `list package`,
  `package add`, with a scratch `DOTNET_CLI_HOME`). What is **recalled** (general knowledge,
  unchecked) says so.

## The fact that sorts everything

Rider is two programs: the IntelliJ window, and ReSharper's engine in a backend process that
computes every C# and F# feature over JetBrains' own protocol. **Rider runs no language server
and no debug adapter for C# or F#**; its debugger, test runner, restore engine and MSBuild
task are its own. So, as for Rust, nothing is ported, and the gap is the engine's:

- **F# is the nearest to parity of any language WEEP takes.** Rider's F# analysis is the F#
  Compiler Service and its formatter Fantomas; FsAutoComplete stands on the same two.
- **C# is the furthest.** ReSharper's 1,075 configurable inspections, ~356 context actions,
  ~48 refactorings and ~385 formatter options against what Roslyn gives an editor through
  roslyn-ls: the compiler, the SDK's 309 `CA` and 120 `IDE` analyzer rules, the analyzer
  packages a project references, Roslyn's fixes and refactorings, both hierarchies, inlay
  hints, code lens, `.editorconfig` formatting. A good IDE in Visual Studio's shape.
- **Around the code nearly everything has an open tool**: netcoredbg over DAP, the `dotnet`
  CLI for build, run, test, watch, F# Interactive and NuGet, MSBuild's JSON queries for the
  project facts, CSharpier and Fantomas, ILSpy. What has none: Hot Reload and Edit and
  Continue while debugging, the predictive debugger, the profilers and dotCover as integrated
  tools, the designers, the game engines.

The probe's tiers after reconciling its two lanes (`00-synthesis.md`): of 187 feature rows,
**83 Tier 1, 44 Tier 2, 60 Tier 3**.

## What the roadmap's rules already decide

- **Decided (rule 1).** Fleet's ids and keys where Fleet has them: the `dotnet/*` actions, the
  `dotnet.*` keys, the run.json types `dotnet`, `dotnet-launch-settings`,
  `dotnet-test-experimental`. Only what Fleet lacks is WEEP's own, under `weep/` and `weep.`.
- **Decided (rule 2).** Build, the build tool's tool, Tests, Coverage, manifest help and the
  toolchain item are the common tools; the pack fills their slots and names no new tool.
- **Decided (rule 3).** What needs ReSharper's engine or JetBrains' own tools is out, and this
  document lists it ("The list of what will be missing").
- **Decided (rule 4).** Nothing of C# or F# shows before a file of theirs is in the workspace;
  no server before Smart Mode; no other process before the user asks; nothing to the network
  unless a `weep.` key in the user's own settings turns it on; WEEP downloads no server, adapter
  or SDK by itself (an install into WEEP's folder on the user's click, once, never updated).
  That covers restore: Rider restores on open, WEEP never does. One exception, accepted by the
  owner (2026-12-28): csharp-ls, the fallback server, restores by itself ("Restore, never" below).
- **Decided (rule 5).** No project model, no wizard, no dialog tree: a folder is opened; no
  New Project or New Solution dialog; no virtual project tree beside Files.
- **Decided (rule 8).** The pack is a bundled pack in `packs/<id>/` (rows as data), with code
  only where a seam needs it, by a native name as `weep-cmake` is.

## Decisions (taken by the owner, 2026-12-20)

### 1. The C# server: roslyn-ls, csharp-ls as the fallback

Evidence (checked by the probe on the same fixture):

| | roslyn-ls 5.7 (MIT) | csharp-ls 0.24 (MIT) |
|---|---|---|
| Diagnostics on the fixture | `IDE0059`, `IDE0060`, `CA1859`, `CS0219`: the SDK's analyzers run with no setup | `CS0219` only: compiler diagnostics, no analyzers |
| Code actions | Roslyn's set with kinds (`refactor.extract`, `refactor.inline`), a "Fix All" twin for each fix, "Suppress or configure issues" | Nearly the same list without kinds; also "Generate overrides...", "Move static members..." |
| Hierarchies, inlay hints, code lens, semantic tokens, formatting | All, as static capabilities | All, by dynamic registration |
| Diagnostics model | Pull, registered dynamically | Pull |
| Projects | `--autoLoadProjects` (finds them from the workspace folders) or its own `solution/open`/`project/open` notifications; answers `workspace/projectInitializationComplete`; loads through its own MSBuild build host | `--solution <file>`, else looks around the root |
| Extras | `--telemetryLevel` (off by default), `--razorSourceGenerator`/`--razorDesignTimePath`/`--extension` for Razor | `--features metadata-uris,razor-support` |
| Who keeps it | Microsoft, the server inside its own VS Code extensions | One maintainer, on Roslyn's workspace |

**Recommended:** one row, C#'s server as a rule like Python's: **roslyn-ls first, csharp-ls
when roslyn-ls is not found** (programs `roslyn-language-server`, then
`Microsoft.CodeAnalysis.LanguageServer` as nixpkgs names it, then `csharp-ls`). roslyn-ls
starts with `--stdio --autoLoadProjects --clientProcessId <WEEP's pid>`, so no notification of
its own is needed to load a folder; the chosen solution (decision 6) is sent as `solution/open`
only where a workspace holds more than one. **Decided by the owner (2026-12-20), as recommended:** csharp-ls stays in the rule as the
fallback, despite its fewer diagnostics and its single maintainer.

To check at rung 1: roslyn-ls's settings sections (recalled: pipe-separated names such as
`csharp|inlay_hints`, which WEEP's `workspace/configuration` answer must map from
`weep.roslyn.*`); its request when a project is not restored (recalled:
`workspace/_roslyn_projectNeedsRestore`, which WEEP must answer with the Restore offer, never a
restore); decompiled and metadata documents (a URI scheme WEEP opens read-only); how
`--autoLoadProjects` chooses among several solutions.
**Checked at rung 1** ("Rung 1: C#'s server"): the sections are answered from `weep.roslyn.*`
by their own names, no map; there is no "needs restore" request in 5.7.0, only a log line once
its own restore is off, said to the user; decompiled types are files in its `TMPDIR` and
generated sources `roslyn-source-generated:` documents, both opened read-only;
`--autoLoadProjects` did not load in 5.7.0, so WEEP sends `solution/open` for a workspace's one
solution, else `project/open` for every project.

### 2. F#: FsAutoComplete

FsAutoComplete 0.83 (Apache-2.0, checked): completion, hover, signature help, navigation,
references, rename, code actions (~60 fixes, recalled), code lens, formatting through Fantomas,
folding, selection ranges, semantic tokens, inlay hints (pipeline hints too, recalled), call
hierarchy, **inline values**; diagnostics by push (`publishDiagnostics`; a pull answers "Method
not found"); its own notifications (`fsharp/notifyWorkspace`, `fsharp/fileParsed`,
`fsharp/documentAnalyzed`, `fsharp/testDetected`). No type hierarchy. No alternative of
standing exists.

**Recommended:** FsAutoComplete as F#'s only server, started with `--state-directory` set to a
folder in WEEP's cache (its default is the working folder, so it would write into the project;
the flag checked, the writes not). Its `fsharp/testDetected` feeds the Tests tool's gutter
beside tree-sitter (decision 4). **Decided by the owner (2026-12-20), as recommended:** FsAutoComplete alone, FSharpLint left at
FsAutoComplete's own default (recalled).

### 3. The debugger: netcoredbg, and what it lacks

netcoredbg 3.1.3 (MIT, Samsung's) is the only open .NET debug adapter. `vsdbg` is Microsoft's
and its licence limits it to Microsoft's own tools (recalled; the owner should read Microsoft's
page once); Rider's debugger is its own. Checked: `--interpreter=vscode` on standard input and
output, `initialize` advertising configuration done, conditional and function breakpoints, set
variable and expression, exception info, exception filter options (`all`, `user-unhandled`),
cancel and terminate; a launch of the fixture stopped at a verified breakpoint with its stack.
It also has `--attach <pid>` and `--server[=port]`.

**It lacks** (not advertised, checked): hit conditions, log points, data breakpoints, step-in
targets (smart step into), goto targets (set next statement), restart frame, loaded sources,
modules, disassembly, read memory; and, recalled: child-process sessions, Source Link and
symbol servers, F# expressions (it evaluates C# syntax), Hot Reload but for a Tizen mode, a
macOS arm64 release.

**Recommended:** netcoredbg on its pipes (no port), as debugpy is; installed on a click from
its pinned GitHub release archive with size and SHA-256 checked (rule 4's second kind of
install, as js-debug's), never updated; else found on `PATH`. Hit counts and log points
emulated by WEEP where the adapter has none (count the stops, evaluate the message, continue),
if the debugger's common layer does not already. A .NET-only folder hides Memory, Disassembly
and data breakpoints (`Rung::NativeDebug`, as for Python). No startup hook and no
`DOTNET_MODIFIABLE_ASSEMBLIES` on a debuggee: nothing armed unasked (Rider arms Hot Reload on
every debug start). **Decided by the owner (2026-12-20), as recommended:** netcoredbg as above; macOS on Apple silicon
without a .NET debugger is accepted for now (that netcoredbg has no release there is recalled,
to check; building it from source is the later way). Since 2026-06 netcoredbg has a release for
it, 3.2.0-1092: pinned 2026-12-22 (rung 4's record, "Apple silicon").

### 4. Tests: `dotnet test`, and which protocol

Rider uses its own runner (`ReSharperTestRunner.dll` under each test project's runtime, over a
port; live). WEEP has `dotnet test`, which drives xUnit, NUnit and MSTest through VSTest, or
through Microsoft.Testing.Platform where the project opts in by `global.json` (its help says
so). Checked flags: `--logger`, `--test-adapter-path`, `--list-tests`, `--filter`,
`--results-directory`, `--settings`, `--no-build`, `--no-restore`. The options for the Tests
tool's feed:

1. **TRX at the end and the console logger's lines live** (`--logger trx;LogFileName=<f>`
   beside `--logger console;verbosity=normal`): no artefact of WEEP's, no port, offline, every
   adapter. TRX holds outcome, duration, message, stack and output per test; the live lines
   give pass and fail as they come. The shape C and C++ already use (gtest's text live, its
   JSON report for places; CTest's lines and `--output-junit`).
2. **A VSTest logger of WEEP's own** (a .NET assembly passed by `--test-adapter-path` and
   `--logger`) speaking the `##weep-test:` protocol, as the web and Python reporters do: live
   starts and ends, test places. But it is a compiled .NET artefact: WEEP would ship a `.dll`
   built outside cargo, or compile it on the user's machine against the SDK's own
   `Microsoft.TestPlatform.ObjectModel` (offline, not checked).
3. **vstest.console's design-mode protocol** (JSON over a socket, the way IDEs drove VSTest
   before; recalled): discovery, runs and a custom test-host launch for debugging. A TCP port
   on 127.0.0.1, which WEEP avoids where it can (web decision 25).

**Recommended:** option 1 first, the `##weep-test:` reader fed by a Rust adapter over the
console lines and the TRX, with option 2 kept for when rows or progress fall short. Gutter
icons from the syntax tree (`[Fact]`, `[Theory]`, `[Test]`, `[TestCase]`, `[TestMethod]`,
`[DataTestMethod]`, and F#'s `[<...>]` forms), F# also from `fsharp/testDetected`; reruns by
`--filter "FullyQualifiedName=..."`; a test debugged by `VSTEST_HOST_DEBUG=1` (the host prints
its pid and waits; recalled) and netcoredbg's attach. Microsoft.Testing.Platform projects:
their own console output first, TRX only where the project has the extension (recalled), to
check. **Decided by the owner (2026-12-20), as recommended:** option 1, option 2 kept in reserve.

### 5. The formatters

**Recommended**, on the web pack's decision 5 (the project's tool where it has one, else the
server's): C# is formatted by roslyn-ls (`.editorconfig`'s `csharp_*` and `dotnet_*` options),
or by **CSharpier** (MIT) where the project has it (a `.csharpierrc*` or `csharpier` in
`.config/dotnet-tools.json`), run on unsaved text as Prettier is in `weep-format`, never
installed by WEEP; F# by FsAutoComplete, which calls Fantomas (Apache-2.0; the project's
`fantomas` tool, else a global one; recalled), a missing Fantomas said with its install line.
`dotnet format` is no formatter here: it is the "cleanup" that rewrites files on disk, a run row
or an action, never on save. Both on Fleet's "On reformat" model, off on save by default.
**Decided by the owner (2026-12-20), as recommended:** the formatters as above; CSharpier's `Auto`
follows Prettier's (on where the project has it).

### 6. The solution without a project model

**Decided (rule 5):** no wizard, no per-language project tree. **Recommended:** the solution
and project files are a fifth build tool behind the seam cargo, npm, CMake and `pyproject` already fill
(`weep_cargo::BuildTool`), in a crate of its own (`weep-dotnet`, as `weep-cmake`), with:

- **A row of its own for the project files** (as CMake's): `.sln`, `.slnx`, `.slnf`,
  `.csproj`, `.fsproj`, `Directory.Build.props`, `Directory.Packages.props`. Its files make
  the build tool present, not C#'s or F#'s rows (as a `CMakeLists.txt` makes CMake present and
  no clangd).
- **Read from files first**: the solutions' project lists (the `.sln` text format and the
  `.slnx` XML), each project's own file for `TargetFramework(s)`, `OutputType`,
  `PackageReference` and `ProjectReference` as written. **MSBuild's evaluation**
  (`dotnet msbuild <proj> -getProperty:... -getItem:...`, JSON, checked form) only on the
  user's act (opening or refreshing the tool), since it is a process and may reach the network
  (below).
- **The tree**: the solution, its projects (an executable, a library, a test project told
  apart by `OutputType` and `IsTestProject`), each with its target frameworks, package and
  project references; Build, Rebuild, Clean, Pack, Run, Debug and Test on them. **Not** a
  virtual file tree: Files stays the tree of the disk; no Dependencies > Imports, Assemblies,
  Analyzers nodes, no file nesting.
- **Which solution**: one found, it is used; several, Fleet's `dotnet/open-solution` and
  `dotnet/set-solution` (on a file chosen in Files) choose, kept in the workspace's `.weep/`
  state, as CMake's presets are; a lone project with no solution above it is its own root (Rider
  makes no `.sln` either).
- **Fleet's ids**: `dotnet/solution/jump-to-tool`, `new-tool`, `show-in-solution`, the build
  actions and their `solution-tree/*` twins answer in a .NET workspace as the common tool's
  (`weep/build/*`) do; `add-package-dependency` and the three others run `dotnet add|remove`.
- **Build output**: MSBuild's canonical lines (`file(line,col): error CODE: message
  [project]`, the form CMake's reader already takes for MSVC) into Problems.

**Decided by the owner (2026-12-20), as recommended:** the build tool as described, and Fleet's
`dotnet/solution/*` ids as aliases of `weep/build/*`.

### 7. The .NET SDK as a toolchain kind

The `dotnet` host picks the SDK itself from `global.json` (`sdk.version`, `rollForward`), so a
kind must not restate that (CMake's reason for having none). But which `dotnet` install runs
is a choice: Fleet's `dotnet.dotnetCli` lists them, and `DOTNET_ROOT`, `PATH`,
`~/.dotnet`, `/usr/share/dotnet`, `/usr/lib/dotnet` hold them. Rider used the system's for
everything the user's code touches (live). **Recommended:** a fourth `weep-toolchain` kind
whose choice is the install root, whose item shows the SDK version the host resolves for the
workspace (`dotnet --version` in the root, on Smart Mode or the selector, with the
environment of "The network"), a `global.json` that no install satisfies said with its line
(`dotnet-install.sh --version <v>`, recalled form), never downloaded (Rider offers an automatic
SDK download; WEEP does not, rule 4). **Decided by the owner (2026-12-20), as recommended:** the .NET SDK is the fourth toolchain kind.

### 8. NuGet help in project files

**Recommended**, on the `weep_crates::Helper` seam as crates.io's and npm's: versions, outdated
hints and completion of package ids in `PackageReference` and `PackageVersion` (central
package management in `Directory.Packages.props`), from what is local first (the restore's
`obj/project.assets.json`, the global packages folder `~/.nuget/packages` or `NUGET_PACKAGES`),
and from nuget.org's public V3 API only under **`weep.nuget.registryLookups`** (default off,
from the user's own settings), with the web pack's rules: only the public feed, nothing when
the `NuGet.Config` chain names another source or clears the defaults, nothing for a package a
`packageSourceMapping` sends elsewhere, no credential sent. Vulnerable and deprecated packages
from `dotnet list package --vulnerable --deprecated --format json` on the user's act (it
reaches the feeds). **Decided by the owner (2026-12-20), as recommended:** `weep.nuget.registryLookups` with npm's rules.

### 9. Installs on a click

**Recommended**: csharp-ls, FsAutoComplete, CSharpier and Fantomas are .NET tools on nuget.org
(recalled), so `dotnet` becomes the third manager of `weep_lang::Package` (after npm and uv):
`dotnet tool install --tool-path <WEEP's folder> <id>`, on the click, under the environment
of "The network". roslyn-ls: its usage line names it `roslyn-language-server`, consistent with
a .NET tool of that name (recalled, to check before offering it); until checked, its install
line only. netcoredbg: the pinned archive (decision 3). **Decided by the owner (2026-12-20), as recommended:** `dotnet` is the third manager (roslyn-ls's
package still to check before it is offered).

### 10. Razor: the route left open

Rung 0 is cheap (tree-sitter `razor`, MIT). Rung 1 has three routes, none checked:
`rzls` (MIT, nixpkgs 10.0.0-preview; recalled that Microsoft has moved to the next route and
may stop publishing it); roslyn-ls's Razor "cohosting" through `--razorSourceGenerator`,
`--razorDesignTimePath` and `--extension` (flags checked), whose assemblies Microsoft ships
inside its unfree VS Code extension though they are built from MIT sources; csharp-ls's
`--features razor-support` (flag checked, behaviour not). **Recommended:** Razor and Blazor at
rung 0 only, the route chosen after each is run on a `.razor` fixture. **Decided by the owner (2026-12-20), as recommended:** Razor and Blazor are in the
pack at rung 0, the route chosen after the three are run on a fixture.
**Rung 0 built (2026-12-20)**: tree-sitter-razor-modern 1.2.1 (MIT), the maintained fork of
the grammar named above, builds cleanly on WEEP's tree-sitter; `.razor` and `.cshtml` are a
row of the pack with C#'s colours and HTML's elements ("Rung 0: text").

### 11. One pack or two

**Recommended:** one bundled pack (`packs/dotnet/`, "C# and F#"): C#, F# and the project files
share the toolchain, the build tool, the debugger and the test runner. **Decided by the owner (2026-12-20), as recommended:** one pack, id `dotnet`, name "C# and F#".

## The list of what will be missing

What Rider has and WEEP's pack will not, grouped by why. Each line: what it is, then what WEEP
has instead, if anything. From the probe's sections 5 to 12 and the live lane's section 12;
re-read when a rung is built.

### A. Needs ReSharper's engine (rule 3)

1. Several hundred of the 1,075 C# inspections (ReSharper's redundancy and code-smell
   families): the compiler's warnings (the 208 ReSharper mirrors), the SDK's 309 `CA` and 120
   `IDE` rules and the project's analyzer packages, through roslyn-ls; the overlap is not
   counted.
2. Value and nullability analysis beyond the compiler's (pessimistic mode, integer ranges,
   dispose analysis): the compiler's nullable warnings and the `CA2000` family.
3. JetBrains' code annotations as analysis input (`[NotNull]`, `[Pure]`,
   `[StringFormatMethod]`, contract and external annotations): none.
4. Solution-wide analysis's "never used" family and its Errors in Solution: roslyn-ls's
   full-solution diagnostics (compiler and analyzers, unused private members) in the Problems
   tool, and the build's warnings.
5. About 356 C# context actions and "apply in wider scope": Roslyn's refactorings (on the order
   of 150, recalled) in the Alt+Enter list, wider scope only through "Fix All".
6. Refactorings with no Roslyn twin: Change Signature, Safe Delete, Inline Field, Parameter
   and Class, Extract Class, Extract Members to Partial, Copy Type, Invert Boolean, Make
   Non-Static, Replace Constructor with Factory Method, Transform Parameters, Use Base Type
   Where Possible, the conversions (abstract class and interface, indexer and method,
   extension and static, global and local `using`), Introduce Variable for Substring, Move
   Instance Method, Move to Outer Scope or Another Type, Push Members Down, Remove Unused
   References, the localisation refactorings: Roslyn's set instead (extract method, introduce
   local, constant and parameter, inline temporary and method, encapsulate field, move type to
   file, generate members, property and method conversions, auto-property).
7. Rename's related symbols, occurrences in strings and comments, and every refactoring's
   conflict step: LSP rename of the symbol, and roslyn-ls's file rename to match a type.
8. Value tracking (where a value comes from and goes): none.
9. Navigate To's exposing and consuming APIs, extension methods of a type, generic
   substitutions, conflicting declarations: none (overloads, function exits and flow targets
   come later from the syntax tree and symbols).
10. Find Usages grouped by read and write across the solution, and usages of related entities:
    a plain references list, read and write told apart in the open file only.
11. Code Vision's inheritor and exposing-API counts and the "IL code" lens: reference counts
    from roslyn-ls's code lens, and the author from blame.
12. Smart (type-matching) completion and ReSharper's ranking: Roslyn's completion with
    unimported types.
13. Postfix completion as ReSharper does it: WEEP's own postfix templates, later (Tier 2).
14. Inlay hints for type conversions and interceptors: parameter-name and type hints.
15. Generating relational comparers, formatting members, delegating members and the dispose
    pattern: Roslyn's generate constructor, equality, overrides, implement interface.
16. Language injections in strings beyond regex and JSON (SQL, HTML): regex and JSON colours
    for `[StringSyntax]` strings through semantic tokens (recalled).
17. The formatter's ~340 ReSharper-only options, the Strict, Spacious and Compact presets,
    alignment in columns: Roslyn's ~40 `.editorconfig` options, or CSharpier.
18. File layout and member rearrangement: none.
19. ReSharper-only syntax styles (trailing commas, empty-string style, named arguments by
    type): `.editorconfig`'s `csharp_style_*` and `dotnet_style_*` with the `IDE` rules.
20. The `.DotSettings` layers and the two Fleet keys that name the engine
    (`dotnet.useDotSettings`, `dotnet.modernQuickFixes`): `.editorconfig` only; the keys absent.
21. Entity Framework analysis, CQRS validation, the Problems view's "SafeCode" tab: none.
22. F#: resolving C# from F# without a build: FsAutoComplete reads C# projects as built
    references (recalled).
23. F#: base and derived types (no type hierarchy in FsAutoComplete): implementations and
    references.
24. F#: about half of ReSharper's ~21 F# redundancy inspections: the F# compiler's
    diagnostics, FsAutoComplete's unused-open and simplify-name analyzers, FSharpLint.
25. Analysis of `.resx`, `Web.config`, XAML (76 inspections) and ASP.NET Web Forms: the files
    edited as text.

### B. Needs JetBrains' own tools: nothing open does it

1. Hot Reload while debugging (apply on step, resume or save) and Edit and Continue: `dotnet
   watch` rows reload while running, without the debugger (but see D.3).
2. XAML Hot Reload (WPF, MAUI) and Blazor WebAssembly Hot Reload: none.
3. The predictive debugger: none.
4. The LINQ debugger, collection visualisers, the debugger's data grid, "Pin to top", object
   marking: the Variables tree and evaluation.
5. The heap Memory view (instances of a type): none.
6. Data breakpoints: none (hidden in a .NET-only folder: since rung 4, with Memory and
   Disassembly, `Rung::NativeDebug`).
7. Set next statement: none.
8. Smart step into: plain step into.
9. Freezing threads, async logical stacks, the Tasks view: threads, stacks and WEEP's Parallel
   Stacks from them.
10. The Modules view: none.
11. F# expressions in the debugger: C#-syntax evaluation, its failure in an F# frame said as
    such (rung 4); stepping and variables in F# code work (seen).
12. Debugging child processes in one session: a netcoredbg session per process, attach by pid
    (rung 4: a .NET process known by its host or its runtime).
13. Crash-dump debugging: none (`dotnet-dump` in the user's terminal).
14. Stepping into decompiled code, Source Link and symbol servers in the debugger: the user's
    own portable PDBs.
15. Mono remote and Unity debugging, the Windows JIT debugger: none.
16. dotTrace, dotMemory, Dynamic Program Analysis and the Monitoring window: the user's
    `dotnet-trace`, `dotnet-counters`, `dotnet-gcdump` in the terminal; a flame graph is the
    roadmap's "Later or never".
17. dotCover's per-test coverage, highlighting by test, continuous testing by affected tests,
    dotMemory Unit: coverlet's whole-run coverage in the Coverage tool (D.11).
18. ReSharper Build (skipping projects whose public API did not change): MSBuild's own
    incremental build with `-m`.
19. The XAML previewer, the WPF previewer, the WinForms designer: none.
20. JIT disassembly and Crossgen on demand: IL and decompiled C# through `ilspycmd` (built at
    rung 6: a type's or an assembly's, after a build, read-only; no live IL view following the
    caret, no "low-level C#").
21. ReSharper's test runner (lazy discovery from metadata, live rows from its own process):
    `dotnet test` (decision 4); rows as each adapter names them.
22. The embedded restore engine and the MSBuild task of Rider's own (projects load with no
    visible process): roslyn-ls's own build host loads them; restore is a visible `dotnet
    restore` on the user's click.
23. ReSharper's Command Line Tools (`InspectCode`, `CleanupCode`): `dotnet format`.

### C. Out by scope or by WEEP's rules

1. Unity, Unreal, Godot, RenderDoc, Noesis, Live++, with their run types, inspections and
   windows, and Fleet's `dotnet-unity-attach` (the roadmap's "Out").
2. Windows- and Apple-only targets: IIS and IIS Express, UWP, WinUI, MAUI and Xamarin devices,
   the iOS, Mac and Android run types, the Mac agent.
3. Cloud: Azure Functions and Azurite, Azure DevOps, publishing to IIS, FTP and Azure,
   Aspire's resource graph and dashboard (its host runs as a `dotnet` row).
4. The Package Manager Console (PowerShell and Visual Studio's automation model).
5. `packages.config` migration, binding redirects, web references (WCF), XDT transforms, T4,
   `.sqlproj` projects: the files edited as text.
6. New Project, New Solution and Add Item dialogs (rule 5): `dotnet new` from a Goto list of
   templates (Fleet's `dotnet/solution/new-project`), later.
7. The Solution view as a virtual tree (Dependencies > Imports, Assemblies, Analyzers,
   Frameworks; file nesting; Show All Files; load and unload): Files, and the build tool's
   tool listing projects and references (decision 6).
8. Solution filters made or edited in the IDE (`.slnf`), "Save as `.slnx`": a `.slnf` read
   as a solution; `dotnet sln migrate` as a command (recalled).
9. Unit test sessions (several, named, locked, appended, persisted with their results): one
   Tests tool.
10. A static method run type: a `dotnet` row or an F# script.
11. Command-line argument presets: run.json's `args`.
12. ASP.NET Core's views of its own (Endpoints, controller-to-view navigation): roslyn-ls's
    route-string colours and completion (recalled); `dotnet user-secrets` and `dotnet dev-certs`
    in the terminal. The roadmap leaves frameworks out of a pack, as Django from Python's.
13. EF6 and EF Core dialogs: `dotnet-ef`'s commands as actions with a prompt, their output in
    the run tool (rung 6: migrations add, list, remove, script; database update, drop; dbcontext
    list, info). EF6 and `dbcontext scaffold` not taken.
14. Docker for .NET and remote debugging over SSH, WSL or Docker: the roadmap's Services and
    "Later or never".
15. NuGet credentials stored by WEEP and the private feeds' sign-in: NuGet's own credential
    providers, untouched.
16. Restore on open, nuget.org asked when the NuGet window opens, the SDK downloaded by itself
    (rule 4): restore on the click, lookups behind a key, a missing SDK said with its line.
17. Rider's `.idea/.idea.<Solution>/` and `*.sln.DotSettings.user`: WEEP writes only its
    `.weep/`.
18. The AI features (the agent plugin, full-line completion, the IDE's MCP servers): never.

### D. Waiting on a decision or a check

1. Razor and Blazor beyond rung 0 (decision 10).
2. ~~The "..." refactorings with options (Extract Interface's members, Extract Base Class, Pull
   Members Up, Move to Namespace): whether roslyn-ls lets a client answer the options;
   meanwhile what it does with its defaults, or nothing.~~ Settled 2026-12-24 on roslyn-ls
   5.7.0: "Extract interface..." resolves straight to an edit made with Roslyn's defaults
   (every public member, `IShape` for `Shape`) and no option is asked of the client. WEEP
   applies it as any fix; a dialog of options stays in A.
3. ~~Hot Reload while debugging through `dotnet watch` with netcoredbg attached: whether the
   runtime applies the deltas with a debugger attached is not determined.~~ Settled 2026-12-24
   (SDK 10.0.404, netcoredbg 3.1.3-1062): `dotnet watch` says "Assembly updates cannot be
   applied while a debugger is attached" and stops applying to that process. Rung 4's refusal
   of a `weep.dotnet-watch` row's Debug stands.
4. C# Interactive: no REPL in the SDK; `dotnet-script` (MIT) or `csharprepl` (MPL-2.0) where
   the user has one, if the owner wants the row.
5. Blazor WebAssembly debugging through Microsoft's debug proxy under js-debug: unverified.
6. Completion and checks in project files (MSBuild properties, items, targets): a community
   MSBuild server exists (recalled, unchecked); package versions come from decision 8.
7. ~~Roslyn's syntax tree view: roslyn-ls's syntax-tree request (recalled) to check.~~ Settled
   2026-12-24: 5.7.0-1.26220.12's assemblies name no such request, so there is nothing to ask.
8. ~~The debugger on macOS Apple silicon: no netcoredbg release for it.~~ Settled 2026-12-22:
   3.2.0-1092 has one, installed on the click as the other systems' are.
9. ~~Debugging a test from its icon: rides on decision 4's protocol.~~ Settled at rung 4:
   `VSTEST_HOST_DEBUG=1` and netcoredbg's attach, from the icon and the Tests tool.
10. ~~Microsoft.Testing.Platform projects (TUnit; xUnit v3 and MSTest in that mode): their output
    and TRX to check before rung 3.~~ Settled at rung 3 ("Rung 3: tests").
11. ~~Coverage: coverlet's collector writes Cobertura (a reader to write; whether the SDK 10 test
    templates reference it is not determined), `coverlet.msbuild` writes lcov (a package the
    project must have); `dotnet-coverage` is closed and not used.~~ Settled at rung 5: the
    collector, its Cobertura report read; SDK 10.0.404's xUnit template references
    `coverlet.collector` 6.0.4 (seen); a project without it is said with the line that adds it.
12. ~~Project SDKs fetched by MSBuild's NuGet resolver while a project is evaluated: whether
    WEEP's evaluations and roslyn-ls's loads can be kept off the network ("The network").~~
    Settled at rung 5 by experiment ("Rung 5: build", "D.12"): `MSBUILDDISABLENUGETSDKRESOLVER=1`
    on WEEP's `--no-restore` lines while a project names an SDK that is nowhere on the machine.

### The counts

| Group | Lines |
|---|---|
| A. Needs ReSharper's engine | 25 |
| B. Needs JetBrains' own tools | 23 |
| C. Out by scope or rules | 18 |
| D. Waiting on a decision or a check | 12 |
| **All** | **78** |

### What WEEP keeps, for balance

Compiler and analyzer diagnostics with fixes and Fix All; completion with import completion,
hover, signature help, navigation, rename, both hierarchies (call hierarchy in F# too), inlay
hints, code lens, semantic tokens, Roslyn's refactorings; `.editorconfig` code style and
naming; formatting by Roslyn, CSharpier or Fantomas; organise imports; decompiled navigation;
the solution in the build tool's tool; build, clean, pack, publish to a folder; NuGet add,
remove, outdated and vulnerable, lookups behind a key; Fleet's three .NET run types, `dotnet
watch`, F# scripts and .NET 10's file-based programs; NUnit, xUnit and MSTest in the Tests
tool; netcoredbg's breakpoints with conditions, functions and exceptions, stepping, variables,
evaluation and setting; coverage through coverlet; F# at near parity.

## Rungs (the plan)

Sizes as the roadmap's (S to XL); the pack as a whole is XL. C# and F# climb together; F#'s
rung 1 is the cheapest of the pack.

| Rung | What | Open tool (licence, version the probe ran) | Size | State |
|---|---|---|---|---|
| 0 Text | C# (`.cs`, `.csx`), F# (`.fs`, `.fsi`, `.fsx`, `.fsscript`): highlighting on Fleet's keys, folds, symbols, brackets, comment marks, `complete-statement` for C#, icons; the colours measured against Fleet on a `.cs` and an `.fs` file with Smart Mode off (Fleet had .NET). Project files: WEEP has no XML grammar, so their row is plain text until one is added (tree-sitter-xml, recalled MIT) | tree-sitter-c-sharp 0.23.1 (MIT), tree-sitter-fsharp 0.3.0-unstable (MIT) | M | Built 2026-12-20 (`lane/dotnet0`, "Rung 0: text" below): tree-sitter-c-sharp 0.25.0, tree-sitter-fsharp 0.3.13, Razor too (tree-sitter-razor-modern 1.2.1); colours measured against Fleet; project files without a row until rung 5 |
| 1 Smart | Decisions 1, 2, 5: roslyn-ls (else csharp-ls), FsAutoComplete, CSharpier, Fantomas; pull diagnostics (C#) and push (F#); the settings sections; metadata documents read-only; the "needs restore" answer; installs (decision 9) | roslyn-ls 5.7.0 (MIT), csharp-ls 0.24.0 (MIT), FsAutoComplete 0.83.0 (Apache-2.0), CSharpier 1.2.6 (MIT), Fantomas 7.0.3 (Apache-2.0) | L | F#'s half built 2026-12-20 (`lane/fs-server`, "Rung 1: F#'s server" below): FsAutoComplete 0.83.0 with Fantomas 7.0.3 through it, its state in WEEP's cache, the dead proxy; the shared .NET plumbing (environment, `dotnet` as install manager, CSharpier) built on `lane/dotnet-tools` ("Rung 1: the shared .NET plumbing"); C#'s half built 2026-12-20 (`lane/cs-server`, "Rung 1: C#'s server" below): roslyn-ls 5.7.0 (5.8.0 the install's pin), else csharp-ls 0.24.0, pull diagnostics, the projects told, no restore of its own and its log said, documents that are no files read-only, the dead proxy; Razor left at rung 0 |
| 2 Run | The .NET SDK kind (decision 7); Fleet's `dotnet` and `dotnet-launch-settings` (profiles as run icons in `launchSettings.json`, Rider's form as behaviour); run icons on `Main`, top-level statements and F#'s `[<EntryPoint>]`; rows offered for each executable project without writing `run.json` until one is edited (Rider's generated rows, as behaviour); F# scripts by `dotnet fsi <file>` and file-based programs by `dotnet run <file>.cs` (WEEP's own types: Fleet has none); `dotnet watch` (WEEP's own type, `--no-hot-reload` a field) | .NET SDK 10.0.404 (MIT) | M | Built 2026-12-20 (`lane/dotnet2`, "Rung 2: run" below): the kind `dotnet` (an install root; `dotnet --version` in the root, `--list-sdks`; a `global.json` no SDK satisfies said with its line), Fleet's two types and WEEP's `weep.dotnet-fsi`, `weep.dotnet-file`, `weep.dotnet-watch`, every line with `--no-restore`, the icons on `Main`, top-level statements, `[<EntryPoint>]`, a script and launch profiles, rows offered per executable project; tested against SDK 10.0.404 offline |
| 3 Test | Decision 4: Fleet's `dotnet-test-experimental`; xUnit, NUnit, MSTest through VSTest; Microsoft.Testing.Platform after a check; the gutter's icons from the tree and FsAutoComplete | `dotnet test`, TRX | M to L | Built 2026-12-20 (`lane/dotnet3`, "Rung 3: tests" below): `dotnet test --no-restore` with the console logger live and a TRX file per project in WEEP's cache, xUnit 2.9.3, NUnit 5.0.0 and MSTest 4.5.3 in C# and F#, a failed equality's sides, rerun failed and one test by `--filter`, test rows offered per test project, the gutter's icons from the tree; Microsoft.Testing.Platform projects (xUnit v3 among them) detected and said not supported yet; `fsharp/testDetected` left |
| 4 Debug | Decision 3: netcoredbg on its pipes; a project, a launch profile, a test (attach), attach by pid; exception filters; emulated hit counts and log points | netcoredbg 3.1.3 (MIT) | M | Built 2026-12-22 (`lane/dotnet4`, "Rung 4: debug" below): netcoredbg 3.1.3 on `PATH` or its pinned release on a click (Linux x64 and arm64, macOS x64, Windows x64; none for Apple silicon, said), a project, a launch profile and a file-based program built first and launched, a test's host attached to through `VSTEST_HOST_DEBUG`, attach by pid to a .NET process, netcoredbg's exception filters, hit counts and log points kept by WEEP's client for any adapter without them; tested against the real netcoredbg; the Breakpoints tool's filters and fields stay hidden by the owner's earlier choice |
| 5 Build | Decisions 6 and 8: the .NET build tool, its tree, build and clean with MSBuild's lines in Problems, restore on the click, NuGet help, coverage (D.11) | `dotnet` CLI, MSBuild's JSON queries, nuget.org's V3 API, coverlet (MIT, recalled) | L | Built 2026-12-22 (`lane/dotnet5`, "Rung 5: build" below): D.12 settled by experiment and applied; `weep-dotnet`, the sixth build tool, after Go's (a folder's `.sln`, `.slnx`, `.slnf`, `.csproj`, `.fsproj` read from files, no evaluation), WEEP's `weep.dotnet-build` type (build, rebuild, clean, restore, pack), MSBuild's lines in Problems, the active solution (`weep.dotnet.solution`, Fleet's `dotnet/open-solution`, `set-solution`, `close-active-solution`), Fleet's `dotnet/solution/*` builds and its two `dotnet.build.*` keys, the Restore link on the not-restored notices, package help on nuget.org's V3 API behind `weep.nuget.registryLookups`, coverlet's Cobertura in Coverage; tested against SDK 10.0.404 and coverlet.collector 6.0.4 |
| 6 Rider's own | Tier 2 picks, each small: IL and decompiled C# of a built assembly; F# Interactive with send line and selection; `dotnet ef` commands; vulnerable and outdated packages as a list; the quick fix's diff preview; the test-to-tested-code jump by name; paste JSON as classes; a `.cs` stack trace's lines as links | `ilspycmd` 9.1 (MIT), `dotnet fsi`, `dotnet-ef` 10.0.2 (MIT), `dotnet list package` | L, item by item | **Built 2026-12-22**, all eight, in two lanes joined the same day ("The join" below). `lane/dotnet6a` ("Rung 6: IL, traces, JSON, the test jump"): IL and decompiled C# through `ilspycmd` (9.1 and 11.3 run), a .NET stack frame's place a link in run, debug and test output and the terminal, paste JSON as classes or records, the test-to-tested jump by name (a common tool). `lane/dotnet6b` ("Rung 6: F# Interactive, EF, packages, the fix's preview"): F# Interactive (`dotnet fsi` 15.2.404) as a console on `weep-repl` with send line and selection, interrupt and restart; EF Core's eight commands through `dotnet-ef` 10.0.2 as actions with a prompt, their output in the run tool; vulnerable, deprecated and outdated packages as the NuGet Packages tool behind `weep.nuget.registryLookups`, since the join also a solution's and a project's "Check Packages" in the build tool's tool; the quick fix's preview over every file an edit reaches |

Each rung ends as the roadmap's "When a phase 2 milestone ends" asks: a gpui-free library
tested against the real tool, each id in `docs/weep-ids.md`, each constant an estimate in
`docs/fleet-probe.md`, the surfaces seen in both skins, the quiet test.

### Rung 0: text

Built 2026-12-20 on `lane/dotnet0`. The bundled pack `dotnet` ("C# and F#", decision 11;
`packs/dotnet`) with three rows and no tool: `csharp` (`.cs`, `.csx`), `fsharp` (`.fs`,
`.fsi`, `.fsx`, `.fsscript`) and `razor` (`.razor`, `.cshtml`), each a grammar and comment
marks (`//` and `/* */`, `//` and `(* *)`, Razor's `@* *@`). The ids are VS Code's and the
servers'; snippets go by `csharp`, `fsharp`, `razor` (a `.razor`) and `aspnetcorerazor` (a
`.cshtml`).

**The grammars**, each vendored under `crates/` and put in through `[patch.crates-io]` with
its `parser.c` gzipped and its large parse states written in tree-sitter's compact form at
build time (tree-sitter-sequel's `compact.rs`; the same trees, checked on the fixtures):

| Grammar | Licence | Its parser in the binary (the static library's size) |
|---|---|---|
| tree-sitter-c-sharp 0.25.0 (the latest; the plan named 0.23.1) | MIT | 2.7 MB, not 5.4 |
| tree-sitter-fsharp 0.3.13 (two grammars: source files and `.fsi` signature files) | MIT | 7.4 MB, not 14.1 |
| tree-sitter-razor-modern 1.2.1 (a fork of tris203/tree-sitter-razor, which extends tree-sitter-c-sharp; LICENSE and NOTICE kept) | MIT | 4.2 MB, not 9.4 |

All three are ABI 15 on WEEP's tree-sitter 0.27.3 and build with `cc` alone (no build script
needed mending; the vendoring is for the size). An `.fsi` file is parsed with F#'s signature
grammar, the F# row's twin, by its extension (`weep_syntax::Language::from_path`).

**Colours**: measured against Fleet 1.48 on a `.cs` and an `.fs` file with Smart Mode off
(`docs/fleet-probe.md`, "C# and F#: the colours of a file"). The queries are WEEP's own on the
grammars' nodes, not the grammars' stock (Neovim's) ones. Two capture rows are new: a C#
struct's or enum's name where declared in Fleet's type-parameter colour (`type.value`), an F#
static member's name as `identifier.method.static`. Fleet paints a C# method's declaration as a
call, F#'s function declarations white and semi-bold, C#'s `this` as a keyword and F#'s self
identifier as `identifier.this`, escapes and format specifiers as their string. What Fleet did
not show is painted by analogy and listed there as estimates, Razor whole among them: C#'s
query fitted to Razor's grammar (`dotnet::razor_highlights`), its directives and transitions
as `metadata`, its elements one combined layer of HTML's grammar through WEEP's injection
setting `weep.named-children` (the element's tokens stay in the layer, its Razor expressions
and attributes are the host's).

**Syntax errors**: C#'s are problems (the grammar parsed 160 files of a real project, some
14,000 lines, without one, and an unparsed `#if` branch is one node, not an error). F#'s are
not: the grammar misread 4 of 82 files of two real projects (some 21,000 lines that compile),
a `#nowarn` between a union's cases among them (`tests/dotnet.rs`). Razor's are not (a young
grammar, HTML inside). FsAutoComplete and roslyn-ls say what is wrong at rung 1.

**Symbols** (every kind an estimate: Fleet's Symbols tool was not seen on .NET files): C#'s
namespaces (block-scoped and file-scoped), classes and records with a primary constructor's
parameters, structs, interfaces, enums with their members, delegates, methods, constructors,
operators, properties, indexers, events, fields and constants, top-level functions, a local
function listed and found but never declared; F#'s modules and namespaces, unions with their
cases, records with their fields, classes with their members (methods, properties, abstract
members with their signatures, static members), interfaces (a type of abstract members alone),
exceptions, a module's `let` functions (with their arguments) and values (a `[<Literal>]` one a
constant), a signature file's `val`s; a Razor component's `@code` members.

**Folds**: braces, `/* */` and `(* *)` comments, C#'s `///` runs; F#'s offside declarations
(a `let`, a type, a member, a module) from the end of their first line to their last code, a
comment after them left out. **Brackets**, comment toggles and the comments and strings the
spellchecker and the TODO tool read (F#'s `///` lines among them). **`complete-statement`** in
C#'s form (IntelliJ's, an estimate): a statement gets its `;`, a head (`if`, `foreach`,
`class`, a method among a class's members) a braced body, a list's item its `,`; an attribute
line gets nothing, an interface's or an abstract method a `;`; F#'s and Razor's close brackets and strings and
end nothing (F#'s blocks go by indentation). Enter in F# goes one level in after a line whose code ends in `=`, `->` or `<-` or in a word
that opens a block (`then`, `else`, `do`, `with`, `try`, `finally`, `function`, `begin`,
`lazy`), through the indent seam Python's took (`weep_syntax::indent`; an estimate of
IntelliJ's F# editor, Fleet's unprobed); nothing steps out, F#'s bodies end by indentation
alone.

**Icons**: WEEP's own outlines, `weep/file-csharp` (a C with a sharp), `weep/file-fsharp` (an F
with one) and `weep/file-razor` (an `@`); no Fleet or Rider drawing, and the expui set has none
for these. The tui skin's `C` green, `F` blue, `@` green.

**What makes the pack show** at this rung: nothing runs for it. A C#, F# or Razor file in the
index makes its row present, which brings no tool, toolchain item, adapter or process (`pack.rs`'
`a_dotnet_folder_brings_nothing_and_its_files_only_text`); a folder of solution and project
files, `global.json`, `Directory.Build.props` and the rest makes nothing of the pack present
(weep-lang's `csharp_and_fsharp_are_text_and_a_project_alone_is_nothing`). The project files
get no row before rung 5: as plain text they need none, and their row is the build tool's
(decision 6), as CMake's is C's and C++'s; a row now would make a project file a language
present before the decision that it brings the build tool's tool applies.

**Seen on screen** (2026-12-20, `xprobe.py` display 353, scale 2, this branch's release build):
the probe's `.cs` and `.fs` files, an `.fsi` and a `.razor` page opened through Goto in the
`fleet` skin and again in the `tui` skin. The `.cs` and `.fs` shots were read by the same
script as Fleet's, token by token: every token the colour Fleet gives it but `side` in the base
call (above); the tree's and the tabs' icons WEEP's own, the status bar's "C#" and "F#". The
`.fsi` file on the signature grammar (its `val`s white and semi-bold, `Make` italic), the Razor
page with its tags in HTML's colours, its `@` words green, its `@code` C#'s; in the tui skin the
letters `C`, `F`, `@` in the tree and the tabs.

**The quiet test** (2026-12-20): `tools/fleet-probe/quiet.py` on eight scenes of the Fleet
fixture (`editor`, `goto`, `fold`, `panels`, `tabs`, `smart`, `search-tool`, `pack-index`),
this branch's release build against `main`'s (`e5bcc7c`, built from an archive of it in a
scratch folder with its own target folder), WEEP under `strace -f -e trace=execve`, displays
355 to 364. The release binary grew from 142.2 MB to 156.8 MB (the three grammars).

| What | Result |
|---|---|
| Programs | the same set from both builds, scene by scene: `git`, `cargo` (and `.cargo-wrapped`), `rustc`, `rust-analyzer` and its proc-macro server; nothing of .NET (no `dotnet`, server or adapter exists for the pack yet) |
| Shots | 59 a build: 41 the same to the pixel in the first pair of runs. Of the 18 others, the three of `pack-index` show the pack in the Plugins tab ("Bundled 11", the row "C# and F# 0.1.0 · dotnet" after Python), as the tab lists every bundled pack whatever the workspace holds; three of `smart` differ by the caret's blink alone; the other twelve (`editor`, `fold`, `goto`, `panels`, `tabs`) by the moment rust-analyzer and `cargo check` answered (a `target` folder in the tree, code vision and semantic colours in one shot and not the other). `main`'s build played again on those five scenes gave shots equal to this branch's to the pixel in all but three of `tabs` (`hover`, `modified`, `tooltip`), which differ between `main`'s own two runs as much |

**Left after rung 0**: the project and solution files as plain text until rung 5 gives them
their row (an XML grammar, tree-sitter-xml, would colour them; not taken now); Razor's colours
not seen in Fleet (a probe of a `.razor` file would settle them); C#'s `#region` and
`#endregion` do not fold as a pair (each is a line of its own in the grammar); the symbol kinds
and `complete-statement` unprobed in Fleet; F#'s grammar misreads some valid code (its errors
are unsaid, but its colours there may be off until the grammar grows); the inheritance marks
came on 2026-12-24 ("The inheritance marks" below); test calls wait for rung 3. Rung 1 next:
roslyn-ls (else csharp-ls) and FsAutoComplete on a file of theirs with Smart Mode on.

### Rung 1: the shared .NET plumbing

Built 2026-12-20 on `lane/dotnet-tools`, beside the servers' lanes (`lane/cs-server`: roslyn-ls
and csharp-ls; `lane/fs-server`: FsAutoComplete and Fantomas through it), which use what is
here and write no plumbing of their own. Checked against the SDK and CSharpier in nixpkgs
(`dotnet-sdk_10`, SDK 10.0.404; `csharpier` 1.2.6).

**The environment of every .NET process WEEP starts** (`weep_toolchain::dotnet::environment()`,
by name `weep_toolchain::environment_of("dotnet")`, in the crate where the SDK's toolchain kind
comes at rung 2; `dotnet::apply(&mut Command)` sets it on a command). Each variable, and why:

| Variable | Why |
|---|---|
| `DOTNET_CLI_TELEMETRY_OPTOUT=1` | Every `dotnet` command sends telemetry otherwise ("The network") |
| `DOTNET_NOLOGO=1` | No welcome banner in output WEEP reads |
| `DOTNET_CLI_WORKLOAD_UPDATE_NOTIFY_DISABLE=1` | No background check of the workload manifests (network) |
| `DOTNET_GENERATE_ASPNET_CERTIFICATE=false` | The first run makes an HTTPS development certificate otherwise: seen on a scratch home, a `.pfx` in `~/.dotnet/corefx/cryptography/x509stores/my` and an `aspNetCertificateSentinel` |
| `DOTNET_ADD_GLOBAL_TOOLS_TO_PATH=false` | The first run adds the global tools' folder to the user's `PATH` otherwise (seen: its `toolpath.sentinel`) |
| `DOTNET_SKIP_WORKLOAD_INTEGRITY_CHECK=true` | The first run's check of the installed workloads (the name is in the SDK's `dotnet.dll`) |
| `DOTNET_STARTUP_HOOKS`, `DOTNET_MODIFIABLE_ASSEMBLIES` taken away when inherited | Hot Reload is never armed by WEEP ("Environment notes from the live lane") |
| `TMPDIR` set to `/tmp/weep-<uid>` when needed | Below |
| `DOTNET_ROOT`, when neither it nor `DOTNET_ROOT_<ARCH>` is set | The install of the `dotnet` on `PATH` (its folder, links followed, when it holds `host/fxr`): a tool's apphost shim does not look on `PATH`, and on NixOS it said "You must install .NET to run this application" without it |

`DOTNET_SKIP_FIRST_TIME_EXPERIENCE` is not set: SDK 10 reads it nowhere (its name, in UTF-8 or
UTF-16, is in none of the SDK's files); the three first-run variables above are what is left of
that experience. With them, a first run on a scratch home wrote only
`10.0.404.dotnetFirstUseSentinel` and NuGet's migration marker.

**The temporary folder, exactly.** .NET puts its Unix sockets in `Path.GetTempPath()`: `TMPDIR`
with a `/` after it, or `/tmp/` where it is unset or empty. A program of WEEP's own made
`NamedPipeServerStream`s with ever longer names: under a 58-byte `TMPDIR` the last that worked
gave a 107-byte path, the next threw "is of an invalid length for use with domain sockets"
(Linux's `sun_path` is 108 bytes with its NUL; macOS's 104). The longest name .NET makes there
is the runtime's diagnostics socket, `dotnet-diagnostic-<pid>-<key>-socket` (seen:
`dotnet-diagnostic-265259-24502467-socket`), at most 53 bytes (a pid of 7 digits, a key of 20);
Hot Reload's pipe is `CoreFxPipe_` and a GUID, 47. MSBuild's and the compiler server's pipes go
to `/tmp` itself. Under a 102-byte `TMPDIR` the diagnostics socket was silently not made. So the
rule (`dotnet::needs_short_temp`): when the temporary folder with its `/` plus 53 bytes passes
107 (103 on macOS), the process gets `/tmp/weep-<uid>` (made once a run, mode 0700, used only
if the user's own and no link; else the inherited one stays and stderr says so). Never on
Windows.

**How a row gets it.** A `[[server]]` row says `environment = "dotnet"`
(`weep_lang::Server::environment`, a new field of the pack format, `docs/plugins.md`): the
server's command (`weep_lsp::servers::find`, `configured`, through `find_for_user`) carries
`weep_lsp::servers::row_environment(row)` in its `env`, applied after the chosen toolchain's
variables when `Client::spawn` starts it (so it wins: the SDK's kind at rung 2 must hand its
chosen install to `dotnet::environment` as `DOTNET_ROOT`, not set it beside). A formatter's `runs.cli` takes the same key. Rows of
the Python and Node.js kinds keep their toolchains' environments as before (the kind's own
variables through the resolver); the SDK's kind at rung 2 adds its install's to this.

**`dotnet`, the third install manager** (decision 9). A server row's
`install.into_folder = { manager = "dotnet", packages = ["<id>"] }` makes the missing-server
notification's link run, on the click only, `dotnet tool install --tool-path
<servers/<row>> <id>` (`--version <v>` added for a package written `<id>@<version>`; one
package an install, a row with more gets no link), in that folder (so a cloned repository's
`NuGet.Config` does not choose where a program WEEP runs comes from; the user's own does) and
under the environment above (`weep_lsp::servers::install_command` returns an `InstallCommand`
with `program`, `args`, `env` and `cwd`, for every manager: npm and uv now also run in their
folder). The tool's shim is put in the folder itself (`<folder>/<command>`, `.exe` on Windows),
the package under `<folder>/.store/<id>/<version>`; the server finding looks there after the
toolchain (none yet) and before `PATH`, never in a project's folder (a project's .NET tool
runs through `dotnet tool run`). Tested against the real SDK with no network
(`crates/weep-lsp/tests/dotnet_tool.rs`): a tiny tool packed with `dotnet pack` into a folder
that a `NuGet.Config` makes the only source, installed by the composed command (0.4 s), found,
run through its shim under the environment; a package the source lacks fails with its name in
the output (by hand: an `http:` source was refused at once, NuGet asking for HTTPS). The siblings' install lines should say what a
user types (`dotnet tool install --global csharp-ls`).

**nuget.org** (checked 2026-12-20 by a plain HTTPS GET, no credentials, of
`https://api.nuget.org/v3-flatcontainer/<id>/index.json` for the versions and of the newest
version's `.nuspec` for its `packageType` and licence):

| Id | On nuget.org | Package type | Newest (stable) | Licence |
|---|---|---|---|---|
| `csharp-ls` | yes, 51 versions | `DotnetTool` | 0.30.0 | MIT |
| `fsautocomplete` | yes, 110 | `DotnetTool` | 0.88.3 | Apache-2.0 |
| `csharpier` | yes, 106 | `DotnetTool` | 1.4.3 | MIT |
| `fantomas` | yes, 377 | `DotnetTool` | 8.1.3 (9.0.0-alpha-003 newest) | Apache-2.0 |
| `roslyn-language-server` | yes, 12, **prereleases only** (5.5.0-2.26078.4 to 5.13.0-1.26514.10) | `DotnetTool` | none stable | MIT; authors Microsoft, repository dotnet/roslyn |

So roslyn-ls is a .NET tool on nuget.org (decision 9's check), but `dotnet tool install` finds
no stable version of it: its row must pin one (`roslyn-language-server@<version>`, which
installs a prerelease) or WEEP must add `--prerelease` (not done here). The id
`Microsoft.CodeAnalysis.LanguageServer` is not on nuget.org; a
`Microsoft.CodeAnalysis.LanguageServer.linux-x64` is (one version, no tool type), the VS Code
extension's form. The commands each package installs (its `DotnetToolSettings.xml`) were not
read: the rows' program names are the servers' lanes'.

**CSharpier** (decision 5), a `[[formatter]]` row of `packs/dotnet/languages.toml` on WEEP's
own keys named as Prettier's (`weep.csharpier.mode`, default `Auto`;
`weep.csharpier.applicableFilesGlob`, default `{**/*,*}.cs`; `weep.csharpier.specificBinary`),
`reformats = true` (it stands in for roslyn-ls's formatting where it runs, as Prettier does for
the web's servers). Found (`weep_format::find`): the program the user names; else the
project's local tool, the nearest tool manifest (`.config/dotnet-tools.json`, then
`dotnet-tools.json`, from the file's folder up, stopping at `"isRoot": true`) that lists
`csharpier`, once restored into the NuGet folder (`NUGET_PACKAGES`, else
`~/.nuget/packages`; a `globalPackagesFolder` elsewhere is not read), run as `dotnet tool run
csharpier -- ...` in the manifest's folder (one not restored is not run: `dotnet tool run` only
says "Run dotnet tool restore", reaching nothing, and WEEP never restores); else a
`.csharpierrc`, `.csharpierrc.json`, `.csharpierrc.yaml` or `.csharpierrc.yml` in the file's
folder or above with a `csharpier` on `PATH`; under `Enabled`, `PATH`, else said missing with
`dotnet tool install csharpier` (the project's line; WEEP never installs it). It runs on the
unsaved text as `csharpier format --write-stdout --stdin-path <file>` (CSharpier 1.x's help;
0.x's `dotnet-csharpier` is not supported), with the reformat's timeout, under .NET's
environment, its answer as minimal edits: about 0.4 s a run on this machine, 0.5 s through
`dotnet tool run`; a file its `.csharpierignore` names prints nothing (the text is left), a
syntax error exits 1 with the compiler's line (`CS1026`) on standard error, said once a file;
CRLF in gives CRLF out (read as the buffer's ending). No range: a selection's reformat formats
the whole file, as Stylelint's. Its "On reformat" rows show only where a `.cs` file is: the
rows' presence is now per formatter (`weep_format::present_rows`; Prettier's no longer show in
a C#-only workspace, nor CSharpier's in a web one). Tested against the real CSharpier both ways
(`crates/weep-format/src/real_dotnet.rs`, `nix-shell -p csharpier dotnet-sdk_10`): beside a
`.csharpierrc.json` (its `printWidth` read), and as a local tool restored from the `.nupkg`
nixpkgs' CSharpier carries, as a folder source, into a scratch NuGet folder.

**Rule 4.** Nothing of this runs or shows without a C# file: the environment is used only by
rows and installs of .NET's, the install only on the click, CSharpier only on a `.cs` file's
reformat and its settings only with a `.cs` file in the index.

**Left**: `--allow-roll-forward` on installs (a tool built for an older runtime on a machine
with only a newer one; the flag is SDK 9's and later, so not passed); `--prerelease` for
roslyn-ls; a `globalPackagesFolder` from `NuGet.Config`; the SDK's toolchain kind (rung 2)
choosing which `dotnet` installs and runs; CSharpier's `server` mode (one process for many
files) if the per-file start is too slow; the probe of Fleet's own words for these rows.

### Rung 1: F#'s server

Built 2026-12-20 on `lane/fs-server` (from `dotnet1`, with `lane/dotnet-tools`' plumbing
merged in), F#'s half of rung 1; C#'s servers are the sibling lane `cs-server`'s.
Checked against nixpkgs' FsAutoComplete 0.83.0 (Apache-2.0), Fantomas 7.0.3 (Apache-2.0) and
the .NET SDK 10.0.404 (MIT), `nix-shell -p fsautocomplete fantomas dotnet-sdk_10`.

**The row** (`packs/dotnet/languages.toml`, `fsautocomplete`): F#'s only server (decision 2),
on `.fs`, `.fsi`, `.fsx` and `.fsscript` files.

- **Started** as `fsautocomplete --state-directory <folder>` (the flags checked against its
  `--help`; it has no `--stdio`, standard input is its default). Its help says the state folder
  "should be a per-workspace location" and defaults it to the working folder, the project, so
  the row names the argument (`state_folder_arg`) and WEEP gives it
  `server-state/fsautocomplete/<root>-<hash>` in WEEP's cache (`servers::state_folder`): one per
  server and root, made before the start, the same at every start. Tested: the folder is made
  and nothing new appears in the project but what MSBuild's design-time build writes into
  `obj/` (`App.AssemblyInfo.fs` and its kin, as every IDE's evaluation does) and an empty
  `bin/Debug/<framework>/` (seen in the Files panel of the screen check).
- **Once a workspace** (`roots = "workspace"`, no root markers): it peeks below the root for
  solutions and projects itself (`AutomaticWorkspaceInit`, its `WorkspaceModePeekDeepLevel`),
  loads a script with no project, and its state folder is per workspace by its own help; root
  markers are exact names, and a project file is `<name>.fsproj`. A workspace of several
  solutions gets FsAutoComplete's own choice (not tried).
- **Settings** under `weep.fsautocomplete.*`, the flat object of its `FSharpConfigDto` sent as
  `initializationOptions` and pushed in `workspace/didChangeConfiguration` as `{"FSharp":
  ...}` (`init_from_settings`, `push_settings`: it never asks). Defaults:
  `AutomaticWorkspaceInit` on (no `fsharp/workspacePeek` and `fsharp/workspaceLoad` from WEEP,
  rule 5), `EnableAnalyzers` off (they load analyzer assemblies from the project's packages,
  `AnalyzersPath`), `GenerateBinlog` off (it writes a binary log). Tested: a user's
  `weep.fsautocomplete.inlayHints.typeAnnotations: false` takes the type hint away. The keys it
  reads (its 0.83 assembly's record fields, read off the binary's metadata, so names only):
  `AutomaticWorkspaceInit`, `WorkspaceModePeekDeepLevel`, `ExcludeProjectDirectories`,
  `KeywordsAutocomplete`, `ExternalAutocomplete`, `FullNameExternalAutocomplete`,
  `ResolveNamespaces`, `SimplifyNameAnalyzer` (with `...Exclusions`), `UnusedOpensAnalyzer`,
  `UnusedDeclarationsAnalyzer`, `UnnecessaryParenthesesAnalyzer`, `EnableAnalyzers`,
  `AnalyzersPath`, `IncludeAnalyzers`, `ExcludeAnalyzers`, `DisableInMemoryProjectReferences`,
  `LineLens`, `EnableReferenceCodeLens`, `CodeLenses`, `PipelineHints`, `InlayHints`,
  `InlineValues`, `Linter`, `LinterConfig`, `UseSdkScripts`, `DotNetRoot`,
  `FSIExtraParameters` (and the shared and interactive ones), `FSICompilerToolLocations`,
  `TooltipMode`, `GenerateBinlog`, `AbstractClassStubGeneration`, `InterfaceStubGeneration`,
  `RecordStubGeneration`, `UnionCaseStubGeneration` (with their bodies and identifiers),
  `AddPrivateAccessModifier`, `Notifications`, `Fsac` (`CachedTypeCheckCount`,
  `ParallelReferenceResolution`, ...), `Debug`. **FSharpLint**: this build carries no
  FSharpLint assembly (no `FSharpLint*.dll` beside it), so `Linter` does nothing here;
  decision 2's "its own default" stands. **Telemetry**: none but OpenTelemetry's exporter,
  off unless `--otel-exporter-enabled`.
- **The network** (rule 4): no setting turns off Source Link, which on go to definition into a
  library fetches the library's source from the address the PDB names (its log: "attempting
  SourceLink"; the SDK's FSharp.Core in nixpkgs names no address, so the test saw it fail
  locally), nor the F# Compiler Service's restore of a script's `#r "nuget: ..."`, which runs
  as soon as the script is read (into `~/.packagemanagement`). So the row takes the web pack's
  dead proxy as an `http` section (`weep.http.*`, `http://127.0.0.1:9`, step 7's decision 3),
  which `set_proxy_env` puts into its process's `HTTP_PROXY` and kin; the user's own
  `weep.json.schemaDownload.enable` takes it away as for Volar's servers. Tested: a script's
  `#r "nuget: Newtonsoft.Json"` fails at `127.0.0.1:9`; the whole module run under `strace -e
  connect` in a network namespace with no route made no connection but to that proxy and local
  sockets. Its MSBuild evaluation did not restore (an `obj/` removed stayed without
  `project.assets.json`) and loaded the project anyway.
- **Install**: `dotnet tool install --global fsautocomplete` as the line, and on the click
  `into_folder = { manager = "dotnet", packages = ["fsautocomplete"] }`, the shared plumbing's
  `dotnet tool install --tool-path servers/fsautocomplete fsautocomplete` (merged from
  `dotnet1`; FsAutoComplete is a .NET tool on nuget.org, newest stable 0.88.3 as that lane
  checked; the install itself not run here, rule 4).
- **Its environment**: `environment = "dotnet"`, so the process gets
  `weep_toolchain::dotnet::environment()` (telemetry, logo and first run off, `DOTNET_ROOT`,
  startup hooks removed, a short `TMPDIR` where the inherited one would break .NET's sockets).
  The live tests set the two variables on the command themselves (they start the row through
  `servers::find`) and run under a short `TMPDIR`.

**Fantomas** (decision 5): Reformat Code on an F# file reaches FsAutoComplete's
`textDocument/formatting` through the common steps (`workspace/smart/format.rs`; no formatter
row, as for Ruff's), off on save by default (`editor.formatOnSave`). FsAutoComplete runs
Fantomas in its daemon mode through `Fantomas.Client`: the project's `dotnet tool` (its
`.config/dotnet-tools.json`), else a global one, else `fantomas` on `PATH` (the last checked:
the test's Fantomas is nixpkgs' on `PATH`; the first two from its messages, "fantomas was
installed locally" and "...globally"). With none it asks the client, `window/showMessageRequest`
"No Fantomas install was found." with "Install locally" and "Install globally", which would run
`dotnet tool install fantomas` (`-g`). WEEP never answers a server's question with one of its
choices (`client.rs`: the answer is `null`), and now says the question as the server's message;
the row's `messages` say it in WEEP's words once a session, with the install lines. Tested with
`PATH` holding no `fantomas` and a scratch home: the words come, and no tool manifest and no
global tool appear.

**Its own notifications**: `fsharp/notifyWorkspace` (the projects loading and loaded, the
workspace's load finished), `fsharp/fileParsed`, `fsharp/documentAnalyzed` and
`fsharp/testDetected` arrive as the client's `Event::Notification` and are read by nobody: the
loading also comes as `$/progress` ("Loading 1 Projects", then "Typechecking <file>"), which the
status bar's lightning already shows. **`fsharp/testDetected` is left to rung 3**: it arrives for
every file the project holds, each with its `tests` (empty for the fixture's), and the Tests
tool's gutter will read it there. Diagnostics are pushed (`publishDiagnostics`), the client's
default; the compiler's code comes as a number (`FS0039` as `39`, source "F# Compiler").

**Semantic tokens** (`semantic_keys`, a field of the table any server row may use): its legend
is LSP's types and modifiers plus `member`, `cexpr`, `text`, `module`, `regexp` and the
modifiers `mutable`, `disposable`, `extension`. Laid on rung 0's file (`SHAPES_FS`), the common
mapping would paint over what tree-sitter paints as Fleet does: a function's and a member's
declaration come as `function` and `method` (a call's colour, not the declaration's), a
namespace as a plain name, a union case in a pattern as a constant, `this` and `_` as values, a
constructor's call as a type, a computation expression's builder as a value. So the row paints
only what the grammar cannot know, a mutable value's underline (`identifier.variable.mutable`,
Fleet's key), and leaves every other token (`*`) to the grammar. Tested on `SHAPES_FS`: of its
tokens only `count`'s four paint.

**Tests** (`crates/weep-lsp/src/fsharp.rs`, seven, against the real servers; skipped with a
message without `fsautocomplete` or `dotnet`, or when the offline restore fails): a project of
two files (`Lib.fs`, `Program.fs`) and rung 0's `Shapes.fs`, and a script, made in a temporary
folder with a `nuget.config` that clears every package source, restored offline (FSharp.Core
comes from the SDK's own `library-packs` folder; checked in a network namespace with no route).
Covered: diagnostics pushed (FS0039 on the right line), its loading as progress and its own
notifications, hover with the doc comment, completion after `Lib.`, go to definition into the
other file, rename across both files, the code action "Replace with 'total'", the inlay type
hint, the state folder and an untouched project; a script with no project (hover, no error);
the semantic tokens as above; formatting through Fantomas; a missing Fantomas said and never
installed; a script's package reference meeting the dead proxy; the user's settings reaching
it. Run with a scratch `HOME`, `DOTNET_CLI_HOME` and `NUGET_PACKAGES`,
`DOTNET_CLI_TELEMETRY_OPTOUT=1`, `DOTNET_NOLOGO=1` and `TMPDIR=/tmp/claude-1000/fs`: build
with `cargo test -p weep-lsp --no-run`, then `nix-shell -p fsautocomplete fantomas
dotnet-sdk_10 --run '<those variables> <test binary> fsharp::'`. Rule 4 in `pack.rs`
(`fsautocomplete_starts_for_an_fsharp_file_alone`): its server is F# files' alone, a solution,
project or other .NET file opened starts nothing.

**Seen** (release build, `xprobe.py` display 381, scale 2, a scratch home, the tools from
nixpkgs on `PATH`, a project of three files restored offline): with `Program.fs` open the
server loaded the project in seconds; FS0039 underlined with its message at the line's end and
the problem badge, the inlay type hints (`: int`), the code vision row of `main` ("[]<string>
-> int | 0 References"), the mutable `Lib.count` underlined, the grammar's colours otherwise
untouched; hover on `Lib.add` with its signature and doc comment (its last line was
FsAutoComplete's raw `<a href='command:fsharp.showDocumentation?...'>`, now dropped by
`markup.rs`; the fix is tested, not seen again on screen); Alt+Enter on `totl`: "Replace with
'total'" with its preview; Reformat Code (Alt+Shift+F) on `Messy.fs`: `let x = 1` and `let f a
= a + 1` through Fantomas; no notification of FsAutoComplete's. The same in the tui skin (the
quick fixes and preview on cells). Not seen: a missing Fantomas's notification (tested only).

**What FsAutoComplete lacks** against Rider's F#: a type hierarchy (decision 2; the inheritance
marks stay tree-sitter's), its decompiled view of a library without Source Link (it answers
"MissingSourceFile" where Source Link has nothing), a restore (WEEP's rung 5 offers it on the
click), a solution chosen among several by the user (rung 5, decision 6).

**Left after F#'s rung 1**: `fsharp/testDetected` for rung 3; the install on a click not
tried against nuget.org; its code lenses (references, signatures)
and call hierarchy reach the common tools as any server's and were not looked at one by one;
inline values (`textDocument/inlineValue`) have no client side in WEEP; `fsharp/signature`,
`fsharp/documentation` and its other requests are not asked; F# Interactive is rung 6.

### Rung 1: C#'s server

Built 2026-12-20 on `lane/cs-server` (from `dotnet1`, with the `dotnet-tools` and `fs-server`
lanes merged in), C#'s half of rung 1. Checked against nixpkgs' roslyn-ls 5.7.0-1.26220.12
(MIT, `Microsoft.CodeAnalysis.LanguageServer`), csharp-ls 0.24.0 (MIT) and the .NET SDK
10.0.404, `nix-shell -p roslyn-ls csharp-ls dotnet-sdk_10`; and roslyn-ls 5.8.0-1.26252.1 from
nuget.org (its .NET tool `roslyn-language-server`, installed once by hand into a scratch folder
to see its shim's name and its load; never by a test).

**The row** (`packs/dotnet/languages.toml`, `roslyn`, named "Roslyn": both run on it): decision
1 as a rule of three programs, the first found wins: `roslyn-language-server --stdio` (the .NET
tool's name), `Microsoft.CodeAnalysis.LanguageServer --stdio` (nixpkgs'), `csharp-ls
--features metadata-uris`. Every flag checked against `--help` of the versions above.

- **No `--clientProcessId`**: roslyn-ls watches the process id `initialize` sends ("Monitoring
  client process <pid> for exit", its log). **No `--autoLoadProjects`**: 5.7.0 "discovered 1
  projects to auto load" and never loaded it (the file stayed a loose file, its diagnostics a
  loose file's, for minutes); 5.8.0 loads it. Both load what `project/open` names, so WEEP tells
  the program its projects itself (`open_projects`, a program's field: `weep_lsp::projects`,
  `smart/projects.rs`): **the plainest rule** until decision 6's choice is rung 5's: the
  workspace's one `.sln` or `.slnx`, where it has exactly one, as `solution/open`; else, none or
  several, every `.csproj` in the workspace's index (not under `bin/` or `obj/`) as
  `project/open`, so nothing goes unloaded and nothing is chosen for the user. Sent once the
  server is ready, and again when the index shows other projects. csharp-ls finds them itself
  (a single `.sln` or `.slnx` at the root, else every project file below it).
- **Once a workspace** (`roots = "workspace"`): Roslyn's workspace holds a whole solution, its
  projects' references to each other and one MSBuild build host; a server per project would load
  each shared project again. No root markers (they are exact names, and a project file is
  `<name>.csproj`).
- **Settings**: roslyn-ls asks `workspace/configuration` for 41 options by their
  `.editorconfig`-like names, a `|` in the section's first part (and the same 21 again under
  `visual_basic|`): `csharp|symbol_search.dotnet_search_reference_assemblies`,
  `csharp|type_members.dotnet_member_insertion_location`, `...dotnet_property_generation_behavior`,
  `csharp|completion.` `dotnet_show_name_completion_suggestions`,
  `dotnet_provide_regex_completions`, `dotnet_show_completion_items_from_unimported_namespaces`,
  `dotnet_completion_items_from_unimported_namespaces_commit_behavior`,
  `dotnet_trigger_completion_in_argument_lists`; `csharp|quick_info.dotnet_show_remarks_in_quick_info`;
  `navigation.dotnet_navigate_to_decompiled_sources`; `csharp|highlighting.` (JSON and regex
  components); `csharp|inlay_hints.` (five `dotnet_enable_inlay_hints_for_*`, three
  `dotnet_suppress_inlay_hints_for_*`, five `csharp_enable_inlay_hints_for_*`);
  `csharp|code_style.formatting.indentation_and_spacing.` `tab_width`, `indent_size`,
  `indent_style`, `csharp|code_style.formatting.new_line.end_of_line`,
  `code_style.formatting.new_line.insert_final_newline`; `csharp|background_analysis.`
  `dotnet_analyzer_diagnostics_scope`, `dotnet_compiler_diagnostics_scope`; `csharp|code_lens.`
  `dotnet_enable_references_code_lens`, `dotnet_enable_tests_code_lens`;
  `csharp|auto_insert.dotnet_enable_auto_insert`; `projects.` `dotnet_binary_log_path`,
  `dotnet_enable_automatic_restore`, `dotnet_enable_file_based_programs`,
  `dotnet_enable_file_based_programs_when_ambiguous`;
  `navigation.dotnet_navigate_to_source_link_and_embedded_sources`;
  `csharp|formatting.dotnet_organize_imports_on_format`. They are answered from `weep.roslyn.*`
  as written (the server's own section `roslyn` is never asked; a section's dots are the path
  into `weep.roslyn`'s tree, its `|` kept): no mapping table to keep. csharp-ls asks for
  `csharp` alone, answered from `weep.csharp-ls.*` (its `CSharpConfiguration`: `logLevel`,
  `applyFormattingOptions`, `analyzersEnabled`, `useMetadataUris`, `razorSupport`, ...).
  **Defaults**: `projects.dotnet_enable_automatic_restore` false, `navigation.`
  `dotnet_navigate_to_source_link_and_embedded_sources` false, `...decompiled_sources` true,
  parameter-name hints (literal arguments too) and type hints (`var`'s and implicit ones) on
  (roslyn-ls' own are off; Rider shows parameter names by default; estimates). **Telemetry**:
  roslyn-ls' `--telemetryLevel` defaults to off (its help), csharp-ls has none.
- **Its environment** (the `dotnet-tools` lane's helper): `environment = "dotnet"`. **The dead
  proxy** (the `fs-server` lane's way): the row's `http` section, so Source Link turned on in a
  workspace's settings, or MSBuild's NuGet SDK resolver for a project that names an SDK the
  install lacks, reaches no network unless the user's own settings turn downloads on.
- **Install** (decision 9, the `dotnet-tools` lane's manager): the line `dotnet tool install
  --global roslyn-language-server --version 5.8.0-1.26252.1 (or: dotnet tool install --global
  csharp-ls)`, and on the click `roslyn-language-server@5.8.0-1.26252.1` into
  `servers/roslyn` (one package a row). roslyn-ls has no stable release on nuget.org (twelve
  prereleases, 5.5.0-2 to 5.13.0-1; MIT, a `DotnetTool` package that asks for its licence's
  acceptance); the pin is the one run here. `Microsoft.CodeAnalysis.LanguageServer` is not on
  nuget.org. csharp-ls is (0.30.0 the newest stable) but is the user's own install.
- **Razor's row gets no server** (decision 10): rzls, roslyn-ls' cohosting and csharp-ls'
  `razor-support` are each still to be run on a `.razor` fixture; roslyn-ls registers watchers
  for `.razor` and `.cshtml` files but WEEP sends it none.

**Restore, never** (rule 4, "The network"). roslyn-ls restores an unrestored project by itself
(`dotnet restore` on it, seen, with its "Restore" progress) unless
`projects.dotnet_enable_automatic_restore` is false. The recalled
`workspace/_roslyn_projectNeedsRestore` does not exist in 5.7.0: with the option off it says
"Project <path> has unresolved dependencies" in its log alone (its `workspace/_roslyn_restore`
and `..._restorableProjects` are the client's requests to it, not used). The row's `logged`
entry says it to the user once a session ("<path> is not restored: its packages are missing
until it is (dotnet restore). WEEP does not restore by itself"; `servers::logged` passes over
the line's own prefix, `[project/open] `, and a path outside the workspace: roslyn-ls' own
project for loose files, `roslyn-canonical-misc/` in its `TMPDIR`). The Restore offer is rung
5's. A project with no package loads unrestored with its compiler and analyzer diagnostics.

**roslyn-ls 5.13** (seen 2026-12-28 with 5.13.0-1.26514.10; the pin is 5.8): told of a created
source it does nothing, though a deleted one, a changed project and a restore's
`project.assets.json` load the project again. And it registers `**/*.json` under a project where
5.8 names that file, which git ignores and WEEP follows only by name. So for a server that is told
its projects and names no file one by one (`Watchers::loose`), a created source is told with its
project as changed (`weep_lsp::projects::projects_of_created`), and the files a restore writes are
followed as if named.

**The exception: csharp-ls** (0.30.0, seen on Windows 2026-12-28; 0.24.0 did not). Once a file is
open it restores an unrestored project by itself, writes its `obj/`, and has no option against it.
The owner keeps it as the fallback all the same. The network stays shut: under the row's dead proxy
a project with a package not on the machine got none (the same run without the proxy downloaded
it). With the user's own `weep.json.schemaDownload.enable` on, which lifts that proxy, it may
download packages.

**Diagnostics** are pulled (`textDocument/diagnostic`, registered after the handshake with
several identifiers; asked with none, the answer holds all of them: the compiler's, the SDK's
analyzers'). The first answers are of a loose file (`IDE0290`, `IDE0005`): roslyn-ls then
sends `workspace/diagnostic/refresh`, which the client now hands on (`Event::RefreshDiagnostics`)
and the app asks again for every open file. Workspace diagnostics (`workspaceDiagnostics: true`
on one registration) are not asked: WEEP's Problems tool keeps to open files and builds.

**Documents that are no files** (`documents`, `weep_lsp::documents`, `smart/documents.rs`).
roslyn-ls answers a declaration in the runtime with a decompiled file it writes into its
`TMPDIR` (`MetadataAsSource/<guid>/DecompilationMetadataAsSourceFileProvider/<guid>/Console.cs`):
opened where it is, its document read-only whatever its permissions (`Document::hold_read_only`;
a file outside the workspace under the server's own `TMPDIR`). A source generator's output
comes as `roslyn-source-generated://...` (found through `textDocument/implementation` on a
`[GeneratedRegex]` partial method), its text from LSP 3.18's `workspace/textDocumentContent`
(`{uri}` gives `{text}`; the recalled `_roslyn_getText` is not in 5.7.0). csharp-ls, with
`metadata-uris`, answers `csharp:/<project>/decompiled/System.Console.cs`, its text from
`csharp/metadata` (`{textDocument: {uri}}` gives `{source}`); without the feature, nothing. Both
kinds are kept as read-only files in `server-documents/<row>/` of WEEP's cache and opened
there.

**Semantic tokens** (`semantic_keys`, the `fs-server` lane's field): roslyn-ls' legend is LSP's
types plus 66 of its own (`controlKeyword`, `extensionMethod`, `field`, `recordClass`,
`stringEscapeCharacter`, `excludedCode`, the `xmlDocComment*`, `regex*` and `json*` families,
...) and the modifiers `static`, `ReassignedVariable`, `deprecated`; csharp-ls' is twenty
standard ones with `static`, registered after the handshake (the client now takes a legend and
trigger characters from a registration, and a `textDocument/semanticTokens` registration as
offering `/full`). Unlike FsAutoComplete's, these tokens tell the kinds rung 0 paints apart
with the same names, so the row maps each kind onto rung 0's key for it, and leaves what rung 0
paints as Fleet does where the server would differ: a struct's and an enum's name (declared, in
`identifier.typeParameter`'s colour), a static method (a call's colour, not italic), a
namespace (a type's, not plain). What Smart Mode adds is where the grammar could not tell the
kind (`Console` before a `.` in a type's colour, a field read alone in a field's); the list is
`docs/fleet-probe.md`'s "C#'s server: what it paints and says". Checked on seven tokens of the
fixture against each server.

**Tests** (`crates/weep-lsp/src/csharp.rs`, two, against the real servers; skipped with a
message without `dotnet` or a server): a project of one file in `/tmp/wcs*/Probe` (a short
path), no package, never restored, the server started from the row as the app starts it, with a
scratch `HOME`, `DOTNET_CLI_HOME`, `NUGET_PACKAGES` and `TMPDIR`. roslyn-ls: the compiler's
`CS0103` and `CS0219` beside the SDK analyzers' `IDE0059` and `CA1859`; "Probe.csproj is not
restored" said from its log and no `obj/project.assets.json` made; its
`workspace/projectInitializationComplete`; hover on `WriteLine`; completion after `shape.`;
rename of `Circle` (three edits); a code action at the unread value; the `radius:` inlay hint;
the semantic tokens on rung 0's keys; a declaration in the runtime into its decompiled file,
handed out; the generated half of `Word()` and its text. csharp-ls: the same requests, its
diagnostics the compiler's alone, its decompiled `csharp:` document's text. Build with `cargo
test -p weep-lsp --no-run`, then `nix-shell -p roslyn-ls csharp-ls dotnet-sdk_10 --run '<test
binary> csharp::'` (half a minute). Unit tests: `projects` (one solution, none or several, the
build folders), `documents` (the schemes, the cache's paths, a kept file read-only, a server's
temporary file), `servers` (the log line said, a dotted program name is its row's: nixpkgs'
`Microsoft.CodeAnalysis.LanguageServer` had been taken for a `Microsoft.CodeAnalysis` with an
extension, so its row's program was never found). Rule 4 in `pack.rs`
(`csharps_server_starts_for_a_csharp_file_alone`): a solution, project, Razor page or other .NET
file opened starts nothing.

**The network**, checked: both servers under `strace -f -e trace=connect,sendto` through a
project's load, the diagnostics, a hover, completion and a declaration into the runtime's
metadata made no connection but to local sockets (its build host's pipes in `TMPDIR`, LTTng's).

**Seen** (2026-12-20, release build, `xprobe.py` displays 371 and 372, scale 2, nixpkgs'
roslyn-ls and SDK on `PATH`, a scratch `DOTNET_CLI_HOME` and `NUGET_PACKAGES`, the fixture's
`Probe` project never restored; the scene is kept in the lane's scratch folder): with
`Program.cs` open the project loaded in seconds; `CS0103` underlined red with its message at
the line's end, `CS0219` and `IDE0059` in a warning's colour, `CA1859`, `IDE0060` and `IDE0290`
as suggestions; the inlay hints `radius:`, `pattern:` and `string?`; the reference counts as
code vision; the colours of rung 0 with `Console` and `Math` in a type's; the documentation
popup on `WriteLine` (its signature, its summary, "Exceptions:"); completion after `shape.`
(`Area` first); Alt+Enter on `unused`: "Remove redundant assignment", its Fix All twin,
"Remove unused variable", "Introduce constant", ..., "Suppress or configure issues", with the
preview of the first; Ctrl+B on `WriteLine` into the decompiled `Console.cs` tab, a typed key
answered by the read-only card. The same in the tui skin. The first run showed two faults,
both mended and seen gone in the second: the loose file's first diagnostics (`IDE0005`) stayed
and `CS0103` never came (roslyn-ls sends `workspace/diagnostic/refresh` only to a client that
says it takes it: `initialize` now says so, `workspace.diagnostics.refreshSupport`), and the
documentation showed `stream\.` and `&nbsp;&nbsp;IOException` (`markup.rs` now reads Markdown's
escapes and HTML's references). The notice of the unrestored project came as the bell's one
notification (not opened in a shot). csharp-ls was not run on screen.

**What each lacks.** csharp-ls: the analyzers (`IDE`, `CA`: the compiler's diagnostics only),
code action kinds, source generators' documents (not checked further), the decompiled view
without `metadata-uris`, a single maintainer (decision 1). roslyn-ls: nothing of the requests
above; against Rider, groups A and B of the list as they stand. Both: no Restore offer (rung 5's
click), no choice among several solutions but WEEP's plainest rule.

**Left after C#'s rung 1**: the Restore offer on the notice (rung 5); workspace diagnostics
into the Problems tool; code lens counts, call and type hierarchy reach the common tools as any
server's and were not looked at one by one (the type hierarchy since tested against both servers and
seen in the app, 2026-12-24, "The inheritance marks"); roslyn-ls' `_vs_onAutoInsert` (`///` doc stubs);
Razor (decision 10); the install on a click not run
against nuget.org by WEEP (rule 4; the package was installed by hand once).

### Rung 2: run

Built 2026-12-20 on `lane/dotnet2` (from `main` with rungs 0 and 1). Checked against nixpkgs'
.NET SDK 10.0.404 (`dotnet-sdk_10`, and the system's on this machine, the same build).

**The SDK's kind** (decision 7; `weep_toolchain::dotnet::sdk`, the fourth kind after Rust's,
Node.js's and Python's; the C# and F# rows name it, `toolchain = "dotnet"`, Razor's does not).

- **Its choice is an install root**: the folder of a `dotnet` host with its `host/fxr`. Which
  SDK of it runs is the host's to pick from `global.json`; WEEP never reads `global.json` to
  choose, and never downloads an SDK.
- **Found from files** (`discover`): the install of the `dotnet` on `PATH` (links followed:
  `/run/current-system/sw/bin/dotnet` and nixpkgs' wrapper resolve to the unwrapped
  `share/dotnet`), `DOTNET_ROOT` and `DOTNET_ROOT_<ARCH>`, `~/.dotnet`, the usual folders
  (Linux `/usr/share/dotnet`, `/usr/lib/dotnet`, `/usr/lib64/dotnet`, `/opt/dotnet`; macOS
  `/usr/local/share/dotnet`; Windows `Program Files\dotnet` and its kin and
  `%LOCALAPPDATA%\Microsoft\dotnet`), and Fleet's `dotnet.dotnetCli` (its sentence names "a
  full path to the executable"; an entry is the executable or its folder, an array or one
  string, through the kind's `list_key`). Each row's SDKs from its `sdk/` folders.
- **Detected**: the `PATH`'s install, else the first found. The kind does not follow a pin
  (`follows_pin` false, as Rust's: the host reads `global.json` itself), so with nothing
  chosen nothing changes and every .NET process keeps rung 1's `DOTNET_ROOT` (the `PATH`'s
  install).
- **The probe** (on Smart Mode or the selector, rule 4): `<root>/dotnet --version` in the
  workspace's root, with WEEP's .NET environment and the install as its root, a 15 s timeout
  (an estimate), and `--list-sdks` for the row's SDKs. The item shows ".NET 10.0.404". A
  `global.json` that no SDK satisfies makes the host fail (exit 155) with "Requested SDK
  version: 99.0.100" (seen): that version is the discovery's missing one, the item reads ".NET
  99.0.100: not installed", the selector has its row "not installed (global.json)", whose
  click says "WEEP installs no toolchain. To install it: dotnet-install.sh --version 99.0.100
  (or, on Windows: dotnet-install.ps1 -Version 99.0.100)" (the scripts' form recalled).
- **The choice reaches every .NET process**: through the resolver, the chosen root first on
  `PATH` and as `DOTNET_ROOT` (the toolchain's variables); and, since a row's environment is
  applied after them (rung 1's "left" note), `weep_toolchain::environment_of_at(name, dir)`
  and `dotnet::environment_at(dir)` give the same root to the servers' rows
  (`servers::row_environment(row, root)`, `find` and `find_for_user`), the formatters' rows
  (CSharpier, at the file's folder) and the runs. Tested: an activated install is
  `DOTNET_ROOT` inside its workspace and not outside (`dotnet::tests`). The install manager's
  command (decision 9) still takes the `PATH`'s `dotnet`: it runs in WEEP's own folder, under
  no workspace (left).

**Fleet's run types** (rule 1; the names and sentences from Fleet 1.48's
`documentation.yaml`, the .NET frontend plugin's `runConfigurations`, in
`tools/fleet-probe/out/documentation.yaml.md`), in `weep_run::dotnet`:

| Type | Fields (source) | Command line |
|---|---|---|
| `dotnet` (".NET Project") | `projectPath`, `solutionPath`, `targetFramework`, `args` (Fleet's); `workingDir`, `environment`, `environmentFile`, `dependsOn` (Fleet's common ones) | `dotnet run --project <p> --no-restore --no-launch-profile [--framework <tfm>] [-- <args>]` |
| `dotnet-launch-settings` (".NET Launch Settings") | `projectPath`, `solutionPath`, `targetFramework`, `profileName` (Fleet's) | `dotnet run --project <p> --no-restore --launch-profile <name> [--framework <tfm>]` |

- Fleet's `args` is a string ("Multiple arguments should be separated with whitespaces"):
  run.json's `args` is now read as an array or as one string of words (shell-split, as the
  web rows' strings), so a Fleet file with a string no longer fails to parse; a rewrite writes
  an array.
- `--no-launch-profile` on a `dotnet` row: without it `dotnet run` applies the launch
  settings' first profile, its arguments and variables (seen: `args=[one,two] WHO=profile`),
  and that is the other type's. `solutionPath` is kept and not passed (`dotnet run` builds the
  project and its references).
- A profile's `commandLineArgs` and `environmentVariables` are applied by the SDK itself
  (checked: `dotnet run -lp Hello` gave `[one,two] WHO=profile`; arguments after `--` replace
  the profile's). Only `commandName: Project` runs; a row naming another (`IISExpress`,
  `Executable`, `Docker`, ...) is refused in words before the start, as is a profile the file
  lacks. An `Executable` profile is a `command` row's (left).
- The folder a row runs in when it names no `workingDir`: the project's (as `cd <project>;
  dotnet run`), an estimate; a profile's own `workingDirectory` is the SDK's to apply.
- Every process of a .NET row gets WEEP's .NET environment at its folder (the chosen install
  as `DOTNET_ROOT`), under the row's own variables; a variable WEEP takes away (Hot Reload's,
  inherited) is set empty, which the runtime reads as unset (a run's command only sets).

**WEEP's own types** (Fleet has none; `docs/weep-ids.md`):

| Type | Fields | Command line |
|---|---|---|
| `weep.dotnet-fsi` (on F#'s row) | `file`, `arguments` (Fleet's `python` row's names) | `dotnet fsi <file> [<arguments>]`, in the script's folder; `dotnet fsi` has no restore of its own (a script's `#r "nuget: ..."` is the user's, and the user's run reaches what it reaches) |
| `weep.dotnet-file` | `file`, `arguments` | `dotnet run --file <file> --no-restore [-- <arguments>]` (SDK 10's `--file`, checked in its help), in the file's folder |
| `weep.dotnet-watch` | `projectPath`, `targetFramework`, `profileName`, `args` (the `dotnet` type's), `noHotReload` (WEEP's, default `true`) | `dotnet watch --project <p> --no-restore --no-hot-reload [--framework <tfm>] [--launch-profile <n> \| --no-launch-profile] [-- <args>]`; `noHotReload: false` arms Hot Reload, with `--non-interactive` (a run's input is closed) |

**No restore** ("The network"). Every line carries `--no-restore` where the command takes it.
A project never restored fails with `NETSDK1004` ("Assets file ... not found. Run a NuGet
package restore", the project in brackets at the line's end): a run step's line of that kind
(`pack::run_notice`, `weep_run::dotnet::restore_words`) is said when the step fails, as the
notification "The run failed": "<project> is not restored, so it cannot be built: dotnet
restore <project>. WEEP does not restore by itself" (the run tab's `RunViewEvent::Said`). The
Restore click is rung 5's. A file-based program keeps its own project in the SDK's
`~/.local/share/dotnet/runfile/<name>-<hash>/`: on a fresh home its `--no-restore` run failed
with `NETSDK1004` (said with `dotnet restore <file>`, which works, checked); where the home had
run another file-based program it ran unrestored (SDK 10 builds a plain one without MSBuild
where it can), so the test takes either.

**Run icons** (rule 2, no language's name in the common code): the entry points are the syntax
tree's (`weep_syntax`'s `entry.rs`, `SyntaxTree::entry_points`, which also took C and C++'s
top-level `main` out of `main_icons.rs`): a C# `static` method `Main` in a class, struct or
record (an instance `Main`, an interface's, or a `Run` none); else the start of the file's first
top-level statement; F#'s function a `[<EntryPoint>]` attribute marks (among others, dotted
or not). An F# script's icon stands on its first line (`pack::program_entries`, Rider's mark on
a script, as behaviour). What an icon starts is `pack::program_launch`'s, now also for C# and
F# (`weep_run::dotnet::launch_of`): a script runs under `dotnet fsi`; a file in an executable
project runs that project (`dotnet` row by the project's name); a library's `Main` gets no
icon; a C# file in no project is a file-based program. **The project of a file**: the nearest
folder from the file's up to the workspace's root holding a `.csproj` or `.fsproj`; with
several there, the one whose text names the file (an F# `<Compile Include>`), else the one of
the file's language, else the one named as the folder, else the first by name.
`launchSettings.json` (in a project's `Properties`) gets an icon on each `commandName:
Project` profile's name (`pack::file_places`, beside a build tool's manifest places in
`workspace/cargo.rs`), its row `dotnet-launch-settings` of the project above `Properties`.
The icons follow edits as C's do and are read again on save.

**Rows offered** (`pack::offered_runs`, Rider's generated rows as behaviour: one per executable
project, none for a library or a test project, live probe): beside run.json's rows the Run &
Debug popup, Goto's run configurations and run-in-context list a `dotnet` row for each
`.csproj` or `.fsproj` in the file index (not under `bin` or `obj`) whose `OutputType` is
`Exe` or `WinExe` (read as text; no MSBuild evaluation), named by the project (its relative
path where two share a name), with `targetFramework` the first of several
`TargetFrameworks` (`dotnet run` refuses to choose). A project run.json already runs (a
`dotnet` row with its `projectPath`), or a name it already has, is not offered again. Nothing
is written until the user edits one: "Edit Configuration" on an offered row appends it to
`.weep/run.json` (through the open document when it is open) and opens it there; "Delete" does
nothing to one. Rider also makes one per launch profile (help page); here the profiles have
their icons in their file instead.

**Debug** is rung 4's: the rows carry no adapter, the gutter's icons offer Run alone, and a
Debug asked for one (the popup's debug action) is refused in words: "WEEP has no debugger for
C# yet: 'dotnet' configurations ('App') run, and are not debugged" (`pack::adapter`, for any
language's type with no adapter).

**Rule 4** (`pack.rs`' `dotnets_runs_wait_for_a_csharp_or_fsharp_file`): a solution, a project
and a `launchSettings.json` alone bring no kind, no status item, no offered row and no profile
icon; a C# or F# file (or a script) brings them all (`Present::runs_type`: an F# file brings
the `dotnet` rows C#'s row holds, both running under the .NET SDK). A `.csproj` alone: nothing
at this rung, by decision 6 and "What makes the tools show" (it brings the build tool's tool,
which is rung 5's). A Razor page brings none (its row has no toolchain).

**Tests**: `weep-toolchain` (discovery on fake installs: `PATH` through a link, `DOTNET_ROOT`,
`~/.dotnet`, the usual folders, duplicates, an install with no SDK, a folder that is none, an
install named by its executable; the host's words; the chosen root as `DOTNET_ROOT`; the probe
against the real SDK: the version in an empty folder, then `global.json` asking 99.0.100 said
missing); `weep-run`'s `dotnet::tests` (every type's command line, `args` as a string, the
profile checks, `OutputType` and `TargetFrameworks`, the project of a file and its rule, the
offered rows, the profiles' places with an escaped name, the restore words; and against the
real SDK in a temporary folder with an empty `nuget.config`: a C# project run before its
restore fails and is said with `dotnet restore` and nothing was restored, then restored
offline: the C# project with arguments and no profile applied, its launch profile with the
profile's arguments and variable, the F# project, the script with arguments, the file-based
program (restored where it needs it), and `dotnet watch` without Hot Reload running the program
and waiting, stopped); `weep-syntax`'s `entry::tests`; the app's toolchain words and `pack.rs`'
rule 4 test. Run with a scratch `HOME`, `DOTNET_CLI_HOME`, `NUGET_PACKAGES` and a short
`TMPDIR` (skipped without `DOTNET_CLI_HOME` or a `dotnet`): `cargo test -p weep-run --no-run`,
then `nix-shell -p dotnet-sdk_10 --run 'HOME=<s> DOTNET_CLI_HOME=<s> NUGET_PACKAGES=<s>/nuget
TMPDIR=/tmp/<short> <test binary> dotnet::'`; also run whole in a network namespace with no
route (`unshare -rn`) on a fresh home: it passed.

**Seen** (2026-12-20, this branch's release build under `xprobe.py`, displays 401 and 402,
scale 2, the system's SDK 10.0.404 on `PATH`, a scratch `HOME`, `DOTNET_CLI_HOME` and
`NUGET_PACKAGES`, a short `TMPDIR`; a workspace of a C# console with a launch profile, an F#
console, an F# script and a file-based program, the projects restored offline; no
FsAutoComplete on `PATH`, so its missing notification came, as rung 1 says): the status item
".NET 10.0.404" at the bar's right end (on a C#, F# or JSON file alike); `select-toolchain`
from Goto's actions: "Toolchains" with "Add .NET SDK..." and "Edit in settings.json", the
install checked with its `dotnet`'s path; the run icon on `Main` (line 5, not on the class);
Run in context there: the tab "App", `dotnet run --project .../App.csproj --no-restore
--no-launch-profile` and "Hello from App, nobody: []" (no profile applied); the Run & Debug
popup with the offered rows "App" and "Tool" and no run.json written; `launchSettings.json`
with an icon on the `App` profile and none on `IIS Express`, its run: "Using launch settings
from ...", "Hello from App, the profile: [one, two]"; F#'s icon on `main` under
`[<EntryPoint>]`; the script's icon on its first line and its run, `dotnet fsi
.../hello.fsx`, "Hello, F# Interactive"; the file-based program's icon on its first
statement and its run failing with `NETSDK1004` (a fresh home: its project under the run's
`XDG_DATA_HOME`, `dotnet/runfile/`), the tab's failure badge, and in the Notifications popup
"The run failed": "<...>/scripts/hello.cs is not restored, so it cannot be built: dotnet
restore ...". The tui skin: the run icons, the popup's two rows, the selector. Not seen: a
Debug refused in words (Alt+Enter on a row of the popup did nothing: the popup offers Debug
only for a type of a language with an adapter; the words are tested only), a `global.json`
no SDK satisfies on screen (tested), `dotnet watch` on screen (tested). After the runs the
SDK's compiler server (`VBCSCompiler`, started by `dotnet run`'s build) stayed, as it does
after a user's own `dotnet build`; it was stopped by hand.

**Left after rung 2**: Debug (rung 4: netcoredbg; the rows' `debug` then true; built, "Rung 4: debug"); the Restore
click on the notification and `dotnet.build.restoreBeforeBuild` (rung 5); an offered row's
icon is C#'s whatever the project's language (the type's row's, `file_of_run_type`); a run
tab of a launch profile named as its project's row shares that tab's name (both "App"); a
profile's own `workingDirectory` and `applicationUrl` left to the SDK and not checked; an
`Executable` profile as a `command` row; the install manager's command under the chosen SDK;
`dotnet watch` of a file-based program; `--list-sdks`' versions shown only in the toolchain's
name (no row of the selector shows it); C# scripts (`.csx`) have no runner (no REPL in the SDK,
D.4); the SDK's compiler server and MSBuild nodes outliving a run (`--disable-build-servers`
or `DOTNET_CLI_USE_MSBUILD_SERVER` not passed: the user's own builds share them).

### Rung 3: tests

Built 2026-12-20 on `lane/dotnet3` (from `main` with rungs 0 to 2). Decision 4, option 1:
`dotnet test` through VSTest, the console logger's lines live and a TRX file at the end, read
by WEEP; option 2 (a VSTest logger of WEEP's own) stays in reserve. Checked against nixpkgs'
.NET SDK 10.0.404 with the packages restored once from nuget.org ("What was fetched").

**Fleet's type** (rule 1): `dotnet-test-experimental` on C#'s row, both C#'s and F#'s rows
naming the runner `dotnet-test` (`packs/dotnet/languages.toml`), so an F# file's tests get
icons and an F# file brings the rows (`Present::runs_type`, rung 2's rule). Fleet's
`documentation.yaml` names its fields and says nothing of them (no sentence, unlike the other
types); WEEP reads them as their names say (`weep_run::dotnet::test_line`):

| Field | Read as |
|---|---|
| `path` | The project, solution or folder `dotnet test` is given, against the root; none: the root |
| `testId` | One test by its full name: `--filter FullyQualifiedName=<id>` (VSTest's operators escaped) |
| `namespace` | The tests whose full name starts with it: `FullyQualifiedName~<namespace>.\|FullyQualifiedName~<namespace>+` (also a class's full name, the gutter's group rows, whose nested classes follow it with `+`: seen missing on screen before the `+` was added) |
| `category` | `TestCategory=<c>\|Category=<c>` (NUnit's and MSTest's category, xUnit's trait) |
| `items` | More `namespace`s and `category`s of the same `path`, any of which; an item naming another path is refused in words (one `dotnet test` a row) |
| `targetFramework` | `--framework` |
| `pathType`, `provider`, `list`, `groupings` | Kept, not read: `dotnet test` tells a project from a solution itself, the adapter is the project's, and the last two are the IDE's view |

The command: `dotnet test [<path>] --no-restore [--framework <tfm>] [--filter <f>] [<args>]`,
in the project's folder (the root without a `path`), under WEEP's .NET environment. Each given
part of the filter narrows (`&`). **Never `--no-build`**: WEEP does not know that the build is
current, and `dotnet test` builds only what changed (decided here). Where the folder's
`global.json` asks for Microsoft.Testing.Platform, the path is given as `--project` or
`--solution` (that `dotnet test` takes no positional path) and a filter is refused in words.

**The runner** (`weep_run::testing::dotnet`, behind the seam, no language's name in common
code):

- **What it follows**: a `dotnet test` (any row resolving to it, a `command` row too), not a
  listing (`--list-tests`) or the help, and not a run on Microsoft.Testing.Platform.
- **The plan** adds `--logger "console;verbosity=normal"` (a line per result: `  Passed <name>
  [6 ms]`, `  Failed ...` with its `Error Message:` and `Stack Trace:` block, `  Skipped ...`),
  `--logger "trx;LogFilePrefix=weep"` and `--results-directory <cache>/test-reports/weep-dotnet-<pid>-<n>`
  (a TRX file per project and framework, `weep_net10.0_<time>.trx`; never the project's
  `TestResults`), and after `--` the run setting `NUnit.DisplayName=FullName` (NUnit's lines
  then name the class, as xUnit's do; the other adapters ignore it). The user's own console
  logger and results folder are taken out, other loggers kept. `DOTNET_CLI_UI_LANGUAGE=en` and
  `VSLANG=1033`: the reader reads English words. `LogFileName` takes no `{assembly}` token
  (checked: written literally), so each project's file is read when its `Results File: <path>`
  line comes, and any left at the end.
- **What the lines carry** (seen): xUnit 2.9.3's names are full (`Demo.X.MathTests.Even(a: 2, b:
  3)`, a nested class after `+`); NUnit's are the method's (`Even(2,3)`) unless told the full
  name; MSTest 4.5.3's are the method's with a space before a data row's arguments (`Even
  (2,3)`), and MSTest has no setting to change that. The results come in batches, not one by
  one, as the test host hands them to the console logger. A solution's projects build and run
  in parallel and their lines name no assembly.
- **The reader** (`DotnetReader`): `Test run for <assembly> (<framework>)` opens a suite (the
  assembly's name, the framework as `net10.0`); a result line whose name is full becomes the
  test's result at once while one assembly runs; every other (MSTest's, a solution's) waits for
  the project's TRX file. The TRX gives every test its class (`TestMethod className`), so every
  framework's names read `<namespace>.<class>.<method>[<arguments>]`: outcome (`NotExecuted` and
  `Inconclusive` as skipped, its reason the message), duration, standard output (NUnit's and
  MSTest's; xUnit v2 keeps none of a test's `Console` output), the message, the stack and the
  place of its first frame with a file (`at M() in /w/Tests.cs:line 9`). A failed test's
  output pane shows its output, then the message and the stack, as the console prints them.
- **A failed equality's sides** (`run/test/show-comparison-failure`, "expected" and "actual"),
  from the frameworks' messages as printed:

  | Framework | Its lines |
  |---|---|
  | xUnit 2.9.3 (and v3's MTP output, the same) | `Assert.Equal() Failure: Strings differ`, `↓ (pos 0)`, `Expected: "expected text"`, `Actual:   "actual text"`, `↑ (pos 0)` |
  | NUnit 5.0.0 | `Assert.That("actual text", Is.EqualTo("expected text"))`, `Expected string length 13 but was 11. Strings differ at index 0.`, `Expected: "expected text"`, `But was:  "actual text"`, `-----------^` |
  | MSTest 4.5.3 | `Assertion failed. Expected strings to be equal.`, ..., `expected:   "expected text"`, `actual:     "actual text"`, `difference: -^`, `Assert.AreEqual("expected text", "actual text")` |

  MSTest before 4's one line (`Expected:<4>. Actual:<3>.`, recalled) is read too. A string's
  quotes are taken off for the diff.
- **The tree**: project, namespace, class, nested class, test; a theory's, test case's or data
  row's rows under their method's row.
- **Rerun failed and one test**: `--filter` with `FullyQualifiedName=<class>.<method>` for each
  (the source's own filter replaced). VSTest's `FullyQualifiedName` of xUnit's and MSTest's rows
  is the method's, so a failed row reruns its method's rows; NUnit's filter takes the method's
  for all its cases too (checked: `FullyQualifiedName=Demo.N.MathTests.Even` ran both cases;
  `...Even\(2,3\)` the one). A test with a custom display name (xUnit's `DisplayName`) reruns by
  the name the tree has, which is no method's (left).
- **Not restored**: SDK 10's `dotnet test --no-restore` on a test project never restored builds
  nothing, says nothing and exits 0 (seen: the test SDK's targets come with the restore). The
  reader says at the end, where no assembly ran and the project's `obj/project.assets.json` is
  missing, "WEEP: <project> is not restored, so it cannot be built: dotnet restore <project>.
  WEEP does not restore by itself", and the build failed. A `NETSDK1004` line is said the same
  way.
- **No listing**: `--list-tests` prints display names alone, no places (`Plan::list` none).

**Microsoft.Testing.Platform** (checked, the decision's last point): with SDK 10, a project on
the platform under VSTest's `dotnet test` fails at build with the platform's own error
("Testing with VSTest target is no longer supported by Microsoft.Testing.Platform on .NET 10
SDK and later. If you use dotnet test, you should opt-in to the new dotnet test experience",
`Microsoft.Testing.Platform.MSBuild.targets`). xunit.v3 4.0.4 is such a project whatever its
`UseMicrosoftTestingPlatformRunner` (seen: `false` still fails). The other `dotnet test`, opted
into by `global.json`'s `"test": {"runner": "Microsoft.Testing.Platform"}`, takes `--project`,
`--solution`, `--no-progress`, `--no-ansi`, `--output Detailed`, prints `passed <name> (16ms)`,
`failed ...` with `  from <assembly> (net10.0|x64)` and the message, and writes a TRX only
through an extension the project references (`--report-trx` refused without
Microsoft.Testing.Extensions.TrxReport; xUnit v3's own `--report-xunit-trx` worked). WEEP
**does not support it yet** and says so: such a project (its `global.json`, an `xunit.v3`
reference, `MSTest.Sdk`, `TestingPlatformDotnetTestSupport`, `UseMicrosoftTestingPlatformRunner`,
`EnableMSTestRunner` or `EnableNUnitRunner` true; `weep_run::dotnet::testing_platform`) gets no
gutter icons and no offered row, its run goes to a run tab, and the platform's refusal is said
in WEEP's words (`testing_platform_words`, through `pack::run_notice` and the reader). Its own
output is readable and is the route for later (a reader of those lines, the frameworks' own
filters: xUnit v3's `--filter-method`, MSTest's and NUnit's `--treenode-filter`, recalled).

**The gutter** (rule 2): `weep-syntax`'s `dotnettests` reads C#'s and F#'s test attributes
through the common test-calls seam (`SyntaxTree::test_calls`, `testcalls::reads`): xUnit's
`Fact` and `Theory`, NUnit's `Test`, `TestCase` and `TestCaseSource`, MSTest's `TestMethod` and
`DataTestMethod`, by the attribute's last name, qualified or not, with or without `Attribute`,
on C# methods, F# module functions and F# members; their classes, structs, records, modules and
types as groups (an outermost one titled by its full name with its namespace, a nested one by
its own, as .NET nests them with `+`). An xUnit `Skip =` or an `Ignore` attribute marks a test
skipped. The runner claims a C# or F# file in a test project VSTest runs (`Runner::claims_source`:
the file's project by rung 2's rule, a test project by its text) and makes each icon a
`dotnet-test-experimental` row in memory: a test's `testId` its full name, a group's
`namespace` its full name. A class's or module's icon runs its tests, a theory's its rows.
**FsAutoComplete's `fsharp/testDetected`** (rung 1 receives it and leaves it unread): left. The
tree gives the same tests for the attribute forms, and what the notification adds (tests the
tree cannot name: an attribute behind an alias, Expecto's lists) runs under no VSTest adapter
WEEP drives (Expecto needs its own adapter or runner) and would need the server, which runs only
in Smart Mode while the icons stand without it.

**Rows offered** (`pack::offered_runs`, rung 2's form): a `dotnet-test-experimental` row per
test project VSTest runs (a `.csproj` or `.fsproj` referencing Microsoft.NET.Test.Sdk, xunit,
xunit.v3, NUnit, MSTest's packages or the MSTest SDK, or with `IsTestProject` true; read as
text), named by the project, written on Edit; a test project is no longer offered as a `dotnet`
run row (xUnit v3's are executables).

**Debug** is rung 4's: `Runner::debug_one` gives nothing, the gutter's icons offer Run alone,
and a Debug of a test row is refused in rung 2's words ("WEEP has no debugger for C# yet").

**Rule 4** (`pack.rs`' `dotnets_tests_wait_for_a_csharp_or_fsharp_file`): a test project and
its solution alone bring no Tests tool, no runner and no offered row; a C# or F# file brings
them; nothing runs until the user asks.

**Tests**: `weep-syntax`'s `dotnettests::tests` (both languages, both namespace forms, nested
types, modules, skips); `weep-run`'s `dotnet::tests` (the type's command lines and filters,
test projects and the platform's projects as text, the offered rows, the refusal's words) and
`testing::dotnet::tests`: the plan's arguments, the names in parts, each framework's sides,
the reader on console lines and TRX files captured from real runs of WEEP's own test projects
(`testing/dotnet/fixtures/`, paths shortened to `/w`, stacks to one frame), the gutter's rows;
and against the real SDK, in a temporary folder with an empty `nuget.config`, the packages from
`WEEP_TEST_NUGET_PACKAGES` (skipped with how to prime it, or without a `dotnet` or a scratch
`DOTNET_CLI_HOME`): xUnit, NUnit and MSTest each in C# and in F#, each with a passing test that
prints, a failing string equality (its sides and its file and line), a skipped test and a
theory, test case or data row of two, then rerun failed (only the failed one) and one test by
its row's `testId`; a test project not restored (said, nothing restored); xUnit v3 refused by
the platform and said. Run as `cargo test -p weep-run --no-run`, then `nix-shell -p
dotnet-sdk_10 --run 'HOME=<s> DOTNET_CLI_HOME=<s> WEEP_TEST_NUGET_PACKAGES=<primed>
TMPDIR=/tmp/<short> <test binary> testing::dotnet::'` (45 s).

**What was fetched** (once, for this lane's runs: a plain restore of public packages from
nuget.org into a scratch `NUGET_PACKAGES`, scratch `HOME`, no credentials, as the Rider live
probe did; floating versions resolved 2026-12-20): Microsoft.NET.Test.Sdk 18.13.0
(Microsoft.TestPlatform.TestHost and ObjectModel 18.13.0, ObjectModel 18.10.2,
Microsoft.CodeCoverage 18.13.0), xunit 2.9.3 (xunit.core, assert, extensibility.core and
execution 2.9.3, xunit.abstractions 2.0.3, xunit.analyzers 1.18.0), xunit.runner.visualstudio
4.0.2, xunit.v3 4.0.4 (its assert, common, core.mtp-v2, extensibility.core, mtp-v2,
runner.common, runner.inproc.console 4.0.4, xunit.analyzers 2.4.0), NUnit 5.0.0,
NUnit3TestAdapter 6.4.0, MSTest.TestAdapter, MSTest.TestFramework and MSTest.Analyzers 4.5.3,
Microsoft.Testing.Platform, .MSBuild, Extensions.Telemetry, Extensions.TrxReport.Abstractions
and Extensions.VSTestBridge 2.5.3, Microsoft.TestPlatform.AdapterUtilities 18.12.0,
Microsoft.ApplicationInsights 2.23.0, Microsoft.Bcl.AsyncInterfaces 6.0.0,
Microsoft.Extensions.DependencyModel 8.0.2, Microsoft.Win32.Registry 5.0.0,
System.Security.AccessControl 6.0.1; FSharp.Core 10.1.404 came from the SDK's own
`library-packs`. 188 MB. Nothing of it is in the repository.

**Seen** (2026-12-20, this branch's release build under `xprobe.py`, display 411, scale 2, the
system's SDK 10.0.404, a scratch `HOME`, `DOTNET_CLI_HOME` and `NUGET_PACKAGES` (the primed
folder), a workspace of the xUnit, NUnit and MSTest C# projects and the xUnit F# project,
restored offline): on `Tests.cs` the run icons on the class and on each test method (one on the
line of a nested class and its test), its menu "Run 'Demo.X.MathTests'" alone (no Debug); the
class's run: the Tests tool with "3 failed 2 passed 1 ignored 6 tests", the tree `XCs` ›
`Demo.X` › `MathTests` › `Even` › `Even(a: 1, b: 2)` and `Even(a: 2, b: 3)`, `Adds`, `Fails`. Two
faults seen there and fixed: the class's icon left out its nested class (the filter now takes
`+` too: then 7 tests with `Inner` › `Nested`), and a failed test's pane said "No output" (its
message and stack now come in its output: "inner says no", the frames with `Tests.cs:line
18`). Show Difference on `Fails`: a tab "Demo.X.MathTests.Fails: expected and actual" with
`expected text` against `actual text`, the quotes off. Rerun Failed Tests: the failed tests
and the theory's passing row ran again (1.74 s), `Adds` kept its result. On `Tests.fs`: icons
on the module (its first line), each `[<Fact>]` and `[<Theory>]` function and the type
`Holder`; the module's run: "2 failed 3 passed 1 ignored 6 tests" with `Holder` › `in a class`
and `even` › `even(n: 1)` (its sides "Expected: 0", "Actual: 1" and `Tests.fs:line 17`). The
tui skin: the icons, the tree with its marks, the failure text and the buttons in brackets
(`± Diff`, `Debug` greyed). FsAutoComplete was not on `PATH`, so rung 1's notification came.
Not seen: an MSTest or NUnit run on screen (tested), the platform's refusal on screen (tested),
the offered test rows in the Run & Debug popup (tested). A probe artefact met on the way: WEEP
started from a `nix-shell --run` kept that shell's `TMPDIR`, removed when it exited, and F#'s
build then failed in MSBuild ("MSB1025 ... FileNotFoundException"); started with a lasting
`TMPDIR` it ran (WEEP's .NET environment replaced a `TMPDIR` only when it was too long; since
2026-12-24 also when it is gone, "What was left, taken up").

**Left after rung 3**: Debug of a test (rung 4: `VSTEST_HOST_DEBUG=1` and netcoredbg's attach,
decision 4; built, "Rung 4: debug"); Microsoft.Testing.Platform's runs (above); a test's place before it runs (TRX has
none, `--list-tests` none; the gutter has the tree's); live results for MSTest and a solution's
projects (option 2's logger would give them); a custom display name's rerun; xUnit v2's
`ITestOutputHelper` output is in TRX's `StdOut` (recalled, not checked); Coverage (rung 5,
D.11); the compiler server (`VBCSCompiler`) outliving a run as it does after the user's own
`dotnet test` (rung 2's note); Fleet's `provider`, `list` and `groupings` unread.

### Rung 4: debug

Built 2026-12-22 on `lane/dotnet4` (from `main` at `bfc6518`, with rungs 0 to 3). Decision 3:
netcoredbg on its pipes. Checked against nixpkgs' netcoredbg 3.1.3-1062 (`nix-shell -p
netcoredbg`) and the system's .NET SDK 10.0.404, the projects restored offline.

**The adapter** (`weep_dap::dotnet`, `packs/dotnet/languages.toml`: `adapter = "netcoredbg"`
on C#'s and F#'s rows; Razor's has none). `netcoredbg --interpreter=vscode` on its standard
input and output, as lldb-dap is: no port, no server. Found as `netcoredbg` on `PATH` (nixpkgs'
and the distributions'), else the pinned release in WEEP's adapters folder.

- **The install on a click** (decision 9 and rule 4, the pattern of js-debug's): netcoredbg is
  on no package manager WEEP drives, so a missing one is said with the link "Install into
  WEEP's folder", which fetches GitHub's release archive for this system, checks its size and
  SHA-256 against the pins in `weep_dap::install` and unpacks it whole into
  `adapters/netcoredbg/3.1.3-1062/`; never updated. Pinned: Linux x64 and arm64 and macOS x64
  (`.tar.gz`) and Windows x64 (a `.zip`, which `install.rs` now unpacks too). The sizes and
  hashes are those GitHub lists for the assets; the Linux x64 and Windows archives were
  downloaded once (2026-12-22) and matched. The unpack was tested on made archives (an
  executable keeps its mode, a zip, a tar called a zip refused); the real download was not
  run through WEEP, and the release's own Linux binary was not run on this NixOS machine
  (nixpkgs' build is the one tested).
- **Apple silicon** had no netcoredbg build in 3.1.3 (its macOS release is x64's). 3.2.0-1092
  (2026-06-25) has one, `netcoredbg-osx-arm64.zip`, pinned 2026-12-22 for that system alone:
  `tests/dotnet.rs` passes with it on macOS 27.2 (launch, attach, a test's host, F#, exception
  filters). The other systems stay on 3.1.3, the version they were tested with.
  Windows on Arm likewise has no pin; its words name building netcoredbg from source.
- **Its environment**: netcoredbg starts under WEEP's .NET environment for the workspace
  (`weep_toolchain::dotnet::environment_at`). Managed debugging goes through the runtime's own
  pipes in the temporary folder, not `ptrace`, so the adapter must have the debuggee's `TMPDIR`
  (WEEP's short one where the inherited one is too long).
- **Its process group**: a program netcoredbg launched outlives it when it is killed (seen:
  left stopped at its breakpoint after the adapter died). netcoredbg therefore starts in a
  process group of its own, which the session's kill takes whole, with the server adapters'
  watchdog for WEEP's own end (`adapters::leaves_its_debuggee`); tested both ways (without the
  group the program outlived the kill).

**What Debug starts** (`weep_run::dotnet::debug`, read off the command line the row runs, so
Debug starts what Run starts; `crates/weep/src/dotnet_debug.rs`):

| Row | Debug |
|---|---|
| `dotnet` (Fleet's), an entry point's icon, an offered row | The project built as `dotnet run` builds it: `dotnet build <project> --no-restore -t:Build -getProperty:TargetPath -getResultOutputFile:<file> [--framework <tfm>]`, its output in the session's run tab; then `dotnet <assembly> <args>` launched under netcoredbg in the run's folder with its variables |
| `dotnet-launch-settings` (Fleet's), a profile's icon in `launchSettings.json` | The same build, then the profile applied as `dotnet run` applies it (seen, SDK 10.0.404): its `commandLineArgs` (the row's after `--` replace them), its `environmentVariables`, `applicationUrl` as `ASPNETCORE_URLS`, its name as `DOTNET_LAUNCH_PROFILE`. A relative `workingDirectory` was not applied by `dotnet run` (seen) and is not here |
| `weep.dotnet-file` | `dotnet build <file>.cs` the same way (SDK 10 builds a file-based program's own project; seen), then its assembly |
| `dotnet-test-experimental` (Fleet's), a test's or a class's icon, the Tests tool's Debug | The row's `dotnet test` line with `VSTEST_HOST_DEBUG=1` (decision 4): its lines in the run tab; at the test host's "Process Id: <pid>, Name: dotnet" netcoredbg attaches to it, and the run goes on to its results beside the session |
| `weep.dotnet-watch` | Refused in words: Hot Reload is `dotnet watch`'s, not the debugger's (D.3) |
| `weep.dotnet-fsi` | Refused in words: an F# script runs inside F# Interactive, which netcoredbg does not debug; its icon offers Run alone |
| A test project on Microsoft.Testing.Platform | Refused in words (no VSTest host waits for a debugger there) |

- **Building first** is a common seam, no language named (`debugger.rs`' `DebugPlan`,
  `Prelude`, `Then`): an adapter's module may hand back a process to run before the adapter,
  its lines in the session's run tab as a cargo build's are, and what starts after it: at its
  end (`Then::Exited`: the build's answer read, the assembly launched) or at one of its lines
  (`Then::Line`: the test host's process id), the process then running on beside the session.
  `pack::debug_start`'s functions return a `DebugPlan` (js-debug's and debugpy's a plain start).
  A failed build says "dotnet build failed (exit code 1)", a project not restored rung 2's
  words; `--no-restore` as everywhere ("The network").
- **The build's answer**: MSBuild writes one asked property's value bare, several as JSON
  (seen: the first try read JSON and failed on screen with "the build's answer is not read",
  fixed the same day); both are read. The file lives in WEEP's cache (`dotnet-debug/`), read
  once and removed.
- **The launch**: `program` is the `dotnet` host the workspace's toolchain gives (nixpkgs'
  wrapper on `PATH` worked, seen), `args` the assembly then the program's arguments.
  `justMyCode` is `weep.debugger.skipDependenciesInStepping` (off by default, as for Python),
  `enableStepFiltering` on. The debuggee gets WEEP's .NET environment under the row's
  variables. Nothing of Hot Reload is armed (decision 3).
- **Attach by process id** (`debugger/attach-to-process`, the common dialog): a process of a
  language present whose adapter attaches to its own goes to that adapter, as Python's does
  (`weep_dap::attach_to`); a .NET process is known by its host's name (`dotnet`) or, on Linux,
  by the runtime in `/proc/<pid>/maps` (`libcoreclr.so`), so an apphost named as its project is
  one too. Any other process goes to the native adapter as before. The dialog lists every
  process under its one group header (unchanged).

**Exception breakpoints**: netcoredbg's own filters as it reports them, `user-unhandled` and
`all`, both off; the store keeps them beside every adapter's. With `all` a session stops at
every exception thrown (a caught one too), each stop's exception info read; an exception that
nothing handles stops whatever the filters say (seen in the tests). **Conditions** are
netcoredbg's own (checked: `i == 3` stops on the fourth pass). **Hit counts and log points** are
WEEP's (`weep_dap`'s `emulate.rs`, generic: any adapter that declares neither
`supportsHitConditionalBreakpoints` nor `supportsLogPoints`): the row goes to the adapter
without them; a breakpoint stop is held back while the client asks for the stopped frame
(netcoredbg names no `hitBreakpointIds`, so the frame's file and line say which breakpoint);
the stop is counted, and the owner sees it only on the hit the condition names; a log point's
`{expression}`s are evaluated in that frame, its line printed to the Debugger Console and the
thread let go. A bare `N` stops on the `N`th hit and every one after (lldb-dap's meaning);
`==`, `>`, `>=`, `<`, `<=` and `%` as written; a condition not read is said once and stops
every time.

**But the Breakpoints tool hides them**: `breakpoints_tool.rs`' `SHOW_BREAKPOINT_EXTRAS` is
false since the twenty-fourth pass (the owner's choice: Fleet's tool lists only line
breakpoints), so the exception filters' group and the Condition, Log message and Hit count
fields do not show in the shipped build, and nothing else in the app edits them (they can be
set only in `layout.json`). This rung did not change that choice. They were seen working on
screen with the flag switched on in a probe build only (below). Until the owner shows them,
netcoredbg's unhandled-exception stop is the one exception stop a user meets.

**What netcoredbg lacks, said where a user would be puzzled**:

- An F# expression is compiled as C# (`x |> string` gives `error CS1525: Invalid expression
  term '>'`): in an F# frame the failure reads "netcoredbg evaluates C# expressions, not F#:
  write it as C# (x * 2, list.Length, s.ToUpper()). <its errors>" (B.11). Simple F# expressions
  that are C# too (`x * 2`) work (seen).
- Interpolated strings (`$"n{n}"`) fail with "InterpolatedStringText not implemented!": said
  as "netcoredbg cannot evaluate interpolated strings". netcoredbg 3.1.3 also takes no member of
  an array (`args.Length` failed, seen), its own words.
- No data breakpoints, no memory, no disassembly: a .NET-only folder now hides Memory,
  Disassembly and Add Data Breakpoint (`Rung::NativeDebug`: C#'s and F#'s rows have an adapter,
  and it is not the native one; a folder of Razor pages alone keeps them, as plain text's
  does). Drop frame says what it says for any adapter without `restartFrame`.
- netcoredbg prints, for every optimized assembly a process loads under Just My Code, "You are
  debugging a Release build of ... (e.g. breakpoints will not be hit)." with no line end: a
  test host's dozen ran together over the run tab (seen, and with `justMyCode` false on an
  attach too). The client drops these lines (`dotnet::is_release_warning`).

**Rule 4** (`pack.rs`' tests): a .NET folder with no C# or F# file brings no adapter, nothing
is looked for or started before the user debugs, and netcoredbg runs only for a Debug or an
attach to a .NET process (the quiet test below).

**Tests**: `weep-dap`'s `emulate::tests` (the hit conditions, a log message's pieces and line,
what is taken out and kept, counts kept across a resend, a condition not read), `dotnet::tests`
(the launch and attach configurations, the test host's line, a .NET process by name and by its
maps, the missing words for each system, the evaluation words, the warnings dropped),
`install::tests` (netcoredbg's pins one a system, a zip unpacked, an executable's mode kept);
`weep-run`'s `dotnet::debug::tests` (each row's build line and launch, a profile applied, a
test line waiting, `watch` and `fsi` refused, the build's answer bare and as JSON) and
`testing::dotnet`'s `debug_one`; the app's `dotnet_debug::tests` and `pack.rs`' rows. Against
the real netcoredbg and SDK (`crates/weep-dap/tests/dotnet.rs`, 7 tests, 13 s, skipped with a
message without netcoredbg, `dotnet` or a scratch `DOTNET_CLI_HOME`; the test host's also
without `WEEP_TEST_NUGET_PACKAGES`): a C# program stopped at a conditional breakpoint with its
frames, locals of two frames, an evaluation, a step and its exit code and output; a hit count
`== 4` stopping once and a log point printing five lines, one with a failed expression; the
`all` filter's three stops (caught, thrown, unhandled) and the unhandled one with no filter;
an F# program stopped, `x * 2` evaluated and `x |> string` said; an apphost attached to by its
pid; an xUnit test host attached to as `VSTEST_HOST_DEBUG` makes it wait, stopped in the test,
the run then passing; a killed session taking its launched program with it. Run as `cargo test
-p weep-dap --test dotnet --no-run`, then `nix-shell -p netcoredbg --run 'HOME=<s>
DOTNET_CLI_HOME=<s> TMPDIR=/tmp/<short> WEEP_TEST_NUGET_PACKAGES=<primed> <test binary>'`.

**Seen** (2026-12-22, this branch's release build under `xprobe.py`, displays 300 to 303, scale
2, the system's SDK 10.0.404, nixpkgs' netcoredbg 3.1.3 first on `PATH`, a scratch `HOME`,
`DOTNET_CLI_HOME`, `NUGET_PACKAGES` and a short `TMPDIR`; a workspace of a C# console with a
launch profile, an F# console and an xUnit C# test project, restored offline; roslyn-ls was on
the machine, FsAutoComplete not, so rung 1's notification came for F#):

| Surface | Fleet skin | tui skin |
|---|---|---|
| A breakpoint set by Toggle Breakpoint, Debug in Context on `Main`'s icon: the run tab's `dotnet build` and "Build succeeded", the stop on line 12 with the execution line, the Debug tool's process, thread "Main Thread", frames `Demo.Program.Square()` and `Demo.Program.Main()` | Seen | Seen on F#: `Demo.Main.square()`, the pipeline's frames, `Demo.Main.main()`; C#'s stop line in the probe build |
| Locals of `Square` (`n`, `square`) and of `Main` (`args: {string[]} {string[0]}`, `who`, `points` expandable, `total`, `i`) | Seen | Seen (F#'s `x: {int} 1`) |
| The Debugger Console: `x * 2` gives `2`, `x \|> string` the words above, in an F# frame | Not seen | Seen |
| A test debugged from its icon (`Adds`): the run tab's `dotnet test`, "Host debugging is enabled", "Process Id: ...", the session "Adds" with the test platform's threads, the stop in `Demo.X.MathTests.Adds()` | Seen | Seen |
| The test's session resumed and ended (before the warnings were dropped, the run tab was filled with netcoredbg's Release-build warnings: that shot made the fix) | Seen | Not seen |
| The exception filters `user-unhandled` and `all` in the Breakpoints tool, `all` switched on and the stop "Exception: Exception thrown: 'System.InvalidOperationException'" at the caught `throw` | Seen, probe build with `SHOW_BREAKPOINT_EXTRAS` on | Seen (the filters' rows `◇ user-unhandled [ ]`, `◇ all [ ]`), probe build |
| A hit count `== 3` set in the tool's field: one stop, `n: {int} 2`; a log point `i = {i}, total {total}`: its five lines in the Debugger Console | Seen, probe build | Not seen |
| Attach by pid, a launch profile's Debug, a missing netcoredbg's words and its install link, a failed build's words, `watch` and `fsi` refused | Tested, not seen | Not seen |

Also met on screen and not this rung's: the Debug tool's process row shows the Rust monogram
for a .NET session too (`debug_tool.rs`' `session_icon`, as the Python pack noted); the run
tab's icon of an F# project's session is C#'s (rung 2's note: the type's row's icon); a session
stopped with Stop takes the run tab's error badge (the common rule for an end without an exit
code).

**Joined with the Python pack's common changes** (`all-int`, 2026-12-22): exception filters
belong to their adapter (`breakpoints.rs`' `offer_filters`), so netcoredbg's `all` and
js-debug's `all` are two entries with a state each (`netcoredbgs_all_is_not_js_debugs`); the
Debug tool's process row shows C#'s icon for a .NET session, a debugged test's attach to its
host included (`debug_tool.rs`' `kind_session_icon`); the attach dialog's header names the
adapter the selected process would be attached with (`pack::attach_title`, `weep_dap::title`:
"netcoredbg" for a .NET process where C# or F# is present, "LLDB" for any process no language
present claims, as batch 13 measured); `pack::debug_start`'s functions return a `DebugPlan`
for debugpy and js-debug as well, and a `link_only` adapter is taken only from a plan that
starts at once (a prelude runs a process first). With the Go pack's close path (`client.rs`'
`part`: `disconnect` before the kill, `terminateDebuggee` false for an attach) the process
group's kill keeps its meaning: a launched program dies with the session, a program attached to
by its id, no member of netcoredbg's group, runs on after the window closes
(`closing_an_attached_session_leaves_the_program_running`). Seen on screen 2026-12-22 in the
joined tree's walk: C#'s icon for a launched and a test's session.

**The quiet test** (2026-12-22): `tools/fleet-probe/quiet.py` on eight scenes of the Fleet
fixture (`editor`, `goto`, `panels`, `pack-index`, `run`, `debug`, `debug-rest`, `smart`: the
Rust debugger's own scenes among them, its attach dialog included), this branch's release
build against `main`'s (`bfc6518`, built from an archive of it in a scratch folder with its own
target folder), WEEP under `strace -f -e trace=execve`, displays 300 to 309, netcoredbg and the
system's `dotnet` on `PATH` in both runs, a scratch `HOME`, git's global and system config off.

| What | Result |
|---|---|
| Programs | the same set from both builds, scene by scene: `git`, `cargo` (and `.cargo-wrapped`), `rustc`, `rust-analyzer` and its proc-macro server, `ps` (the attach dialog's list) and `sh`; no `netcoredbg`, no `dotnet` |
| Shots | 90 a build: 82 the same to the pixel. The 8 others: the caret's blink (a 4 px box in `debug-rest` `quick-evaluate`, `debug` `ended` and `floating-panel-hover`, `panels` `left-hidden`, `smart` `parameter-info`), the attach dialog's process ids (`debug` `attach`), and the moment rust-analyzer and `cargo check` answered (`debug-rest` `file`: inlay hints and "cargo check" in one build's shot and not the other's; `run` `run-json`: the status bar's check) |

**Left after rung 4**: the Breakpoints tool's extras (the owner's choice, above); a test host
left waiting when WEEP itself is killed during a debugged test (seen once, the probe's window
closed under it; Stop and a normal quit end it, seen 2026-12-24); F# scripts
under the debugger; attach to a process started outside WEEP with another `TMPDIR`
(netcoredbg cannot reach its pipes; not said in WEEP's words); `justMyCode` on attach seems not
to apply (the Release-build warnings came with it false; not checked further); netcoredbg's
release archives through WEEP's click on a real download (tested on made archives only);
Windows and macOS not run; exception filters per exception type (`supportsExceptionOptions`
is false in netcoredbg 3.1.3) and the `all` id shared with js-debug's (one row for both, as
Python's `uncaught`); a launch profile's `workingDirectory`, `executablePath` and
`Executable` profiles; child processes (B.12: a session per process, attach by pid);
Hot Reload with the debugger (D.3, refused); Source Link and symbol servers (B.14).

### Rung 5: build

Built 2026-12-22 on `lane/dotnet5`, against .NET SDK 10.0.404 and coverlet.collector 6.0.4.

#### D.12: MSBuild's NuGet SDK resolver, by experiment

Scratch projects under `strace -f -e trace=connect`, a scratch home and packages folder, an
environment of `env -i`; after the first two runs every run inside a network namespace with no
route (`unshare -rn`), so that an attempt shows as a refused connect and nothing leaves.

| Case | Line | Connections to port 443 | Result |
|---|---|---|---|
| `<Project Sdk="X/1.0.0">`, X nowhere | `dotnet msbuild p.csproj -getProperty:TargetFramework` | to nuget.org (`api.nuget.org/v3-flatcontainer/<id>/index.json`) | exit 1, MSB4236 |
| `<Sdk Name="X" />` with `global.json`'s `msbuild-sdks` | the same | the same | exit 1 |
| the same two, `MSBUILDDISABLENUGETSDKRESOLVER=true` | the same | 24 attempts: `true` is not read | exit 1 |
| the same two, `MSBUILDDISABLENUGETSDKRESOLVER=1` | the same | **0** | exit 1, "The NuGetSdkResolver did not resolve this SDK because it was disabled by the MSBUILDDISABLENUGETSDKRESOLVER environment variable." |
| an SDK already in the global packages folder, no variable | the same | **0** | the property, exit 0 |
| the same, `=1` | the same | 0 | exit 1: the restored SDK is refused too |
| X nowhere, a dead proxy in one of `http_proxy`, `https_proxy`, `HTTPS_PROXY`, `ALL_PROXY` | the same | to 127.0.0.1:9 only, also with a `NuGet.Config` naming a proxy of its own or another source | exit 1; a restored SDK still resolves |
| the same with `no_proxy` naming nuget.org | the same | direct attempts again | the proxy is defeated unless `no_proxy` is emptied |

So: the resolver fetches at evaluation, whatever `--no-restore` says; the variable (found as a
string in the SDK's `Microsoft.Build.NuGetSdkResolver.dll`) is the switch, its one value `1`;
it switches off the folder's lookup with the fetch. Hence the rule built
(`weep_run::dotnet::sdks`, `guard`): a `dotnet` line WEEP composes that never restores (it says
`--no-restore`, or is `clean` or `msbuild`) gets the switch only while a project it stands for
(the project, a solution's projects, a folder's) names an SDK, in its `Sdk` attribute, an
`<Sdk>` or `<Import Sdk>` element or the `Directory.Build.props` and `.targets` above it,
versions from `global.json`'s `msbuild-sdks`, that is neither in the chosen install's
`sdk/<version>/Sdks` (or `packs`) nor in the global packages folder (`NUGET_PACKAGES`, else
`~/.nuget/packages`). Everything else keeps the resolver, so Aspire's, MSTest's and the
Traversal SDK build once restored. The build that gets the switch fails in the resolver's own
line, which WEEP says as "`<project>` names an SDK that is not on this machine ...: dotnet
restore `<project>`" with the Restore link. It is set in the one place a .NET row's
environment is made (`RunConfig::command`), so runs, tests, the debug build and `dotnet watch`
have it, and in the coverage run. The dead proxy was not taken for these lines: the user's
program would inherit it.

**A slip, said plainly**: the first two runs of the experiment were on the real network before
the namespace, and sent two made-up SDK ids that began with the project's name to nuget.org
(a lookup of an id that does not exist). The ids were renamed `Example.*` and every later run
was in the namespace.

#### What was built

- **The crate `weep-dotnet`** (no gpui): `project` (a folder's solutions and project files as
  a `weep_cargo::build::Project`), `msbuild` (an MSBuild file as written, with the chars of
  what the help edits), `messages` (MSBuild's lines as findings), `nuget`, `registry`, `help`
  (the package help), `cover` (coverlet). `weep_run::dotnet` got `solution` (the three
  solution formats read as text), `sdks` (D.12) and the build row.
- **The row** `msbuild` in `packs/dotnet/languages.toml`: `.csproj`, `.fsproj` and `.slnx` as
  plain text with XML's comment marks, the build tool `dotnet`, the manifests `*.sln`,
  `*.slnx`, `*.slnf`, `*.csproj`, `*.fsproj`, the run type `weep.dotnet-build`; no toolchain
  kind, server, runner or adapter, so a project file alone brings the build tool's tool and
  nothing else. A manifest written `*.<extension>` is new in the pack format
  (`weep_lang::manifest_named`, `weep_cargo::build::manifest_named`; `docs/plugins.md`).
- **The tree**, read from files alone (nothing runs when a workspace opens): each solution of
  a folder, its solution folders as groups, each project with its kind as its text says
  (Program by `OutputType`, Tests by the test packages, else Library) and its target
  frameworks as written (its own, else the nearest `Directory.Build.props`'), under it
  "Packages" and "Projects" (its references); the folder's project files no solution lists
  beside them; a listed project that is not there noted "missing". A row's actions: Build,
  Rebuild, Clean, Restore, Pack (and Test on a solution or a test project; Run and Debug on a
  program), Remove on a package (`dotnet remove <project> package <id>`).
- **`weep.dotnet-build`**: `dotnet build|clean|restore|pack [<path>] [--no-restore]
  [--no-incremental] [-c <configuration>] --nologo -tl:off [<args>]`; fields `path`, `action`
  (`build`, `rebuild`, `clean`, `restore`, `pack`), `configuration`, `args`. `-tl:off`:
  MSBuild's terminal logger redraws its lines. `-clp:NoSummary` was tried and is not taken
  (`dotnet build` asks for the summary itself), so the reader counts a finding once.
- **MSBuild's lines as problems**: `file(line,col[,line,col]): error|warning CODE: message
  [project]` and `file : error CODE: message` (a project's, NuGet's and the SDK's errors, on
  the file's first line), read from any .NET row's step and from a `command` row that runs
  `dotnet build` and its kin; the Problems tool shows `dotnet CS0029`.
- **The active solution**: the workspace setting `weep.dotnet.solution`. Fleet's
  `dotnet/open-solution` lists the workspace's solutions (the declarations' list's frame),
  `dotnet/set-solution` takes the solution selected in Files or the active tab's,
  `dotnet/close-active-solution` takes the choice away. The tree notes it "active", and
  roslyn-ls is told to open it (`weep_lsp::projects::opening_chosen`) where there are
  several.
- **Fleet's ids** (rule 1): `dotnet/solution/jump-to-tool` and `new-tool` as spellings of
  `weep/build/jump-to-tool`; `dotnet/solution/build-solution`, `rebuild-solution`,
  `clean-up-solution` on the active solution (the only one where none is chosen),
  `build-project` on the project of the file at hand, each with its `dotnet/solution-tree/*`
  twin as a spelling. WEEP's own: `weep/dotnet/restore`. Fleet's keys:
  `dotnet.build.restoreBeforeBuild` (the user's own settings alone: a build row then drops
  `--no-restore`) and `dotnet.build.parallelProcessCount` (`-m:<n>`).
- **Restore on the click**: the "Restore" link on rung 2's "The run failed" notice and on
  rung 1's server notice ("`<project>` is not restored"), where the notice names a solution or
  project file that is there; the tree's Restore; `weep/dotnet/restore`. Each a
  `weep.dotnet-build` row with `action: restore` in a run tab: the only start of the pack that
  fetches.
- **Package help** in a `.csproj` or `.fsproj` (`PackageReference`, `PackageVersion`,
  `GlobalPackageReference`; `Version`, `VersionOverride` and a `<Version>` child): beside a
  version "latest: x", a warning with its update for a newer release, a deprecated or unlisted
  version, a version or an id nuget.org does not have, "resolved: x" where
  `obj/project.assets.json` resolved another; completion of ids (the autocomplete service,
  two letters typed) and versions (newest first, prereleases once a `-` is typed). Off by
  default behind `weep.nuget.registryLookups`; with it off the kept answers and the global
  packages folder still complete versions. npm's rules: only nuget.org, never for a project
  whose `NuGet.Config` chain (the folders above it, the user's own) names another source or
  clears nuget.org away, nor one whose file sets `RestoreSources`; what is no package id
  (a property, a half-typed tag) is never sent; a request carries the id or the typed prefix
  and `User-Agent: weep/<version>`. Answers kept 30 minutes in WEEP's cache (`nuget/`).
- **Coverage**: `dotnet test [<path>] --no-restore [--filter <f>] --collect:"XPlat Code
  Coverage" --results-directory <scratch>`, each `coverage.cobertura.xml` read (the class's
  own lines; a branch line not wholly taken is partial), through the common seam; a project
  without the collector is said with `dotnet add <project> package coverlet.collector`.

#### What was tested, and against what

`weep-dotnet`'s unit tests (25) and `weep-run`'s for `solution`, `sdks` and the build row; the
registry against an HTTP server on the machine (what is asked, what is kept, nothing with the
lookups off). Against the real SDK 10.0.404 (`crates/weep-dotnet/tests/real.rs`, offline, the
packages from `WEEP_TEST_NUGET_PACKAGES`): a `.slnx` of three projects read as a tree; a build
before a restore fails and is said; the restore row; the build; a broken source's CS0029 and
CS0168 as findings, each once; rebuild; clean; coverlet 6.0.4's report as lines (run, partial,
not run) for the folder and for one test of a row; a package removed through its row; the
missing collector said; a project naming an SDK that is nowhere built with the switch, MSBuild's
"disabled" line and WEEP's words. nuget.org's three answers were read once by hand for public
ids (`xunit`, `newtonsoft.json`, a deprecated package) to fix the shapes.

#### What was seen on a screen

`xprobe.py` on displays 301 (the `fleet` skin) and 302 (`tui`), scale 2, a debug build, a
scratch home and packages folder, on a solution of four projects (a program, a C# and an F#
library, xUnit tests) with a second solution of one project in a subfolder. In both skins:
Goto's actions ("Build Solution", "Open Solution...", "Jump to .NET Tool", "Refresh .NET
Projects"); the tree with its solution folders, kinds and target frameworks and a row's
menu; a build's run tab and its CS0029 and CS0168 in Problems as `dotnet CS0029`, once each;
the project file's hints, warnings and the deprecation of a version against nuget.org itself
(four public ids sent), and "not looked up: NuGet.Config names another package source" with a
local source; Run with Coverage's lines in the editor and "all the solution's tests, through
dotnet test (coverlet)" in the Coverage tool; with two solutions the refusal to guess, the
Solutions list, the choice written to `.weep/settings.json`, noted "active" in the tree, and
taken out by Close Active Solution. In the `fleet` skin also: the not-restored notice with
its Restore link, the restore it runs, and version completion ("latest" on the newest). The
notice's card and the completion popup are the common ones and were not looked at again in
`tui`. One fault found there and mended: with no editor open the list left the keyboard
nowhere; it now rests where the workspace's focus rests.

Seen and left: a hint sits right after the version, inside the attribute's quotes (as the
other manifest helps place theirs after the version's text); a project file's language reads
"Plain text" in the status bar's item, its row having no grammar.

#### Left after rung 5

- `tools/windows/cross.sh check` was not run in the lane: the machine's Nix store has no
  `rustc-1.100.0-src.tar.gz` and the lane fetched nothing for it. The lane adds no
  `cfg(windows)` code; the join should run it. (It did: "The join", below.)

- No MSBuild evaluation: a property set by a condition, an import or `Directory.Build.targets`
  is not seen (the first written value counts); a project a solution names through a property
  is not found; `.vbproj` and other project types are listed and built, not read.
- A `packageSourceMapping` is not read (any other
  source refuses the lookups whole); vulnerabilities (rung 6's list); floating versions and
  ranges are not judged; a `globalPackagesFolder` of a `NuGet.Config` is not read.
- The registration's older pages are not fetched: a deprecation or an unlisted mark is known
  for the newest page's versions (all of them for a package of few versions).
- Fleet's `dotnet/solution/add-package-dependency`, `add-project-dependency`,
  `remove-*-dependency` (Remove is a tree action), `new-project`, `add-existing-project`,
  `show-in-solution`, `run-unit-tests`, the target framework and project context selectors,
  `reset-build-tools`, and the keys `dotnet.autoSpawnSolutionView`,
  `dotnet.autoFocusSolutionView`, `dotnet.msbuild`: not bound.
- A solution in a folder beside its projects' folder shows them once; a project two solutions
  of one folder list shows under both. More than eight lone project folders: the common limit.
- The SDK scan does not follow a project's own `<Import Project="...">`; a `command` row and
  the terminal are the user's own and get no switch.
- The Restore link restores what the notice names: the first project MSBuild said was not
  restored, not the solution the build was of (the tree's Restore and `weep/dotnet/restore`
  restore the solution).
- The Tests tool's own not-restored words carry no Restore link (its notice is inside the
  tool). roslyn-ls told another solution while it runs was not watched live. (Both taken up
  by the join, below.)

#### Choices made for the owner

1. **The resolver's switch only where an SDK is missing**, not on every line and not a dead
   proxy: unconditional, it breaks projects whose NuGet SDK is restored; a proxy would be
   inherited by the user's program. Recommended as built.
2. **No evaluation of WEEP's own** (no "Evaluate with MSBuild" action): the tree is what the
   files say. Cheaper and quiet; the cost is conditions and imports. Recommended until a
   user misses a target framework.
3. **The active solution is a workspace setting**, `weep.dotnet.solution`, not a row of
   `layout.json`: a server and a teammate can read it. Fleet's three ids write it.
4. **`weep.dotnet-build` is one type with an `action` field**, not five types.
5. **`dotnet.build.restoreBeforeBuild` from the user's own settings alone**, as "The network"
   said; a workspace's file cannot make a build fetch.
6. **A project file alone has no toolchain kind**: the row `msbuild` brings the tree and the
   build rows, and `dotnet` is the one on `PATH` until a C# or F# file brings the kind.
7. **Any other package source refuses the lookups whole**, a local folder too; finer
   (`packageSourceMapping`) is left.
8. **The action titles are WEEP's words** ("Build Solution", "Open Solution..."): Fleet's
   .NET plugin did not load in the probe, so its titles were not seen.
9. **The Problems tool's source is `dotnet`** for every code (CS, FS, MSB, NU, NETSDK).

### Rung 6: IL, traces, JSON, the test jump

Built 2026-12-22 on `lane/dotnet6a` (from `main` at `24805e7`), four of rung 6's items; the
other four (F# Interactive, `dotnet ef`, the packages list, the quick fix's diff preview) are the
sibling lane `dotnet6b`'s, the build tool (rung 5) `dotnet5`'s. Checked against the system's
.NET SDK 10.0.404, nixpkgs' `ilspycmd` 9.1 and the .NET tool `ilspycmd` 11.3.0 (installed once
by hand into a scratch folder from nuget.org, as rung 1 did with roslyn-ls; never by a test or
by WEEP unasked). Rider's forms were read for behaviour alone (the probe's static lane: the IL
viewer's actions, `RiderPasteJsonAsClasses` and `...AsRecords`, the Test Linker's affixes, the
stack trace explorer); Fleet 1.48 has no id for any of the four, so every id is WEEP's own
(`docs/weep-ids.md`), every word and constant an estimate (`docs/fleet-probe.md`, "C# and F#:
IL, traces, JSON, the test jump").

**IL and decompiled C#** (`weep/dotnet/show-il-code`, `weep/dotnet/show-decompiled-code`;
`weep_run::dotnet::ilspy`, `workspace/dotnet_views.rs`, the file's name since the join):

- **The assembly**: the active C# or F# file's project (rung 2's rule), built as a debug
  session builds it (rung 4's line, `dotnet build <project> --no-restore -t:Build
  -getProperty:TargetPath -getResultOutputFile:<file>`, the first of a project's
  `TargetFrameworks`: a project of `TargetFrameworks`, even of one, answers no `TargetPath`
  from its outer build), off the main thread, a toast "Building <project>..." meanwhile, a
  failure said with its first error line (or rung 2's restore words). The build is the plainest
  means on `main`; **rung 5's build tool should feed it at the join** (its build's assembly, and
  its Problems).
- **The view**: `ilspycmd --disable-updatecheck [-il] [-t <type>] -r <the assembly's folder>
  <assembly>`. **`--disable-updatecheck` is needed for rule 4**: without it ilspycmd 11.3
  connected to nuget.org on port 443 at every run (seen under `strace -e connect`); with it,
  no connection (11.3 and 9.1). The type is the one under the caret by its metadata name
  (`weep_syntax::dotnettypes`: namespaces' dots, `+` before a nested type, `` `N `` after a
  generic's; an F# top-level module by its dotted name, a type in a module nested), else the
  whole assembly; a type ilspycmd does not find (an F# module the compiler renamed) falls back
  to the whole assembly. ilspycmd 9.1 prints the whole assembly's IL whatever `-t` says, 11.3
  the type's alone: either way the document opens at the type's `.class` header, decompiled C#
  at its declaration.
- **The document**: written into WEEP's cache (`decompiled/<assembly>-<hash>/<type>.il` or
  `.cs`), opened read-only (the read-only card on a typed key, seen), the C# in C#'s colours,
  the IL plain (no IL grammar). **No server is told of it** (`dotnet_views::is_generated`):
  roslyn-ls took a decompiled F# module as a loose file and marked 169 errors (seen; its
  references unresolved), now none; the grammar's own syntax errors stay where ILSpy writes
  names C# cannot (`Circle@DebugTypeProxy`, 4 in an F# union's view).
- **ilspycmd found** in WEEP's folder (`tools/ilspycmd`) before `PATH`. **Missing**, it is said
  with `dotnet tool install --global ilspycmd` and the link "Install into WEEP's folder", which
  runs `dotnet tool install --tool-path <WEEP's folder> ilspycmd` (decision 9's manager, the
  servers' `install_args`) on the click alone. Run with `DOTNET_ROLL_FORWARD=Major` over WEEP's
  .NET environment, so a tool built for an older runtime runs where only a newer one is (11.3
  runs on .NET 10 as is; the release archive of 9.1 targets .NET 8).
- **Go to definition into metadata** (the brief's "if cheap"): roslyn-ls already answers it with
  decompiled source (rung 1, its own ICSharpCode.Decompiler, `...dotnet_navigate_to_decompiled_sources`
  on), csharp-ls with `metadata-uris`; only FsAutoComplete has none without Source Link, and its
  failure names no assembly or type to decompile. Not built (left).

**A stack frame's place as a link** (`packs/dotnet`' `output_links`, a new language row field;
`weep_terminal::links::LineForm`). The common link reader (`find_links`, the terminal's, the run
tab's) takes the forms of the languages present: a regular expression with `path` and `line`
groups, here `\bin (?P<path>\S.*?):line (?P<line>\d+)`, the runtime's English words (a .NET
stack trace's `at Ns.Type.M() in /w/File.cs:line 12`). No language is named in common code; the
form is data, and only while a C# or F# file is in the workspace (rule 4: `Present::link_forms`,
given to every terminal and run tab, and again when the index changes). It reaches the run tab
(Run, and a debug session's tab), the terminal and, new, the **Tests tool's output pane**, which
had no links: its rows now carry the run tool's link spans in both skins (`test_tool.rs`,
`row_with_links`, the run tool's `wrap_spans` and `link_parts`), a link split over wrapped rows
as the run tool splits it, a click emitting the tool's `Jump`. An absolute path is drawn in
`link`'s colour and opened by Ctrl+click (Fleet's form for a path), a relative one underlined
and opened by a click.

**Paste JSON as classes or records** (`weep/dotnet/paste-json-as-classes`, `...-as-records`;
`weep_run::dotnet::json_classes`, gpui-free): the clipboard's JSON at the caret of a C# file as
System.Text.Json types: `Root` for an object (an array's objects merged), properties in the
JSON's order in PascalCase with `[JsonPropertyName]` where the name is not the key, `int`,
`long`, `double`, `bool`, `string`, `T[]`, nullable where a value is `null` somewhere or missing
from some of an array's objects, a nested object's type named by its property (singular for an
array's items), classes' never-null references initialised so a nullable context does not warn;
`using System.Text.Json.Serialization;` put after the file's usings (else before its first code)
in the same undo step, every line after the first indented as the caret's line. An action, not
a paste handler: WEEP's paste has no seam that offers anything (left).

**The test-to-tested jump by name** (`weep/goto-test`, a common tool:
`weep_search::counterpart`, `workspace/test_jump.rs`; the rule as data, `test_names`, a new
language row field, `["{}Tests", "{}Test"]` on C#'s and F#'s rows): from the type under the
caret (the tree's `declared_types`, innermost first, then the types round it), else the file's
name, to the files of its tests, or from a test to what it tests, found by name in the index
among the extensions of the rows sharing the rule (a C# test of F# code, an F# test of C#), the
nearest by folders first; opened at the type's declaration where the file's tree declares one.
One found opens, several are the popup list under the toolbar (the usages' form, `show_list`),
none is said. No server is asked: it works without Smart Mode. **No chord**: IntelliJ's Go to
Test (Ctrl+Shift+T) is Fleet's `tabs/reopen-closed-tab`, which Fleet's `intellij` preset keeps,
so `intellij-weep.json` cannot take it (`Keymap::merge_preset`'s rule, its test).

**Rule 4** (`pack.rs`' `rung_6_waits_for_a_csharp_or_fsharp_file`): a solution, project or
`global.json` alone brings none of the five actions and no link form; an F# file brings the
views and the jump, not the paste; nothing runs (no build, no ilspycmd) before the user asks.
`pack::LANGUAGE_ACTIONS` now offers a start named with several languages where any of them is.

**Tests**: `weep-terminal`'s `links::tests` (the .NET form: an absolute and a relative frame, a
folder with a space, a missing file, the same text without the form, a form with a column, a
pattern without its groups); `weep-syntax`'s `dotnettypes::tests` (C#'s kinds, namespaces of
both forms, nesting, generics, `@` names; F#'s modules, types, groups, backticks; the caret's
type); `weep-search`'s `counterpart::tests`; `weep-run`'s `ilspy::tests` (the lines, the folder
before `PATH`, the IL and C# lines of a type, the failures' words) and `json_classes::tests`
(the classes and records of a sample, names, the using's place, the indent, what makes no
type); against the real tools (`dotnet/rung6_tests.rs`): a C# library and an F# project built by
the view's line and viewed by ilspycmd (a type, a nested one, a generic one, IL of each, the
whole assembly, a missing type and assembly said, an F# module and a type in it), passed with
9.1 (nixpkgs) and with 11.3 (the .NET tool); the classes and records made from a JSON sample
compiled with `Nullable` and `TreatWarningsAsErrors` into a program that reads the JSON back and
prints every value right. The app's `pack.rs` rule 4 test, `test_jump::tests`,
`dotnet_views::tests`. Run as `cargo test -p weep-run --no-run`, then `nix-shell -p ilspycmd
--run 'HOME=<s> DOTNET_CLI_HOME=<s> NUGET_PACKAGES=<s> TMPDIR=/tmp/<short> <test binary>
rung6'` (10 s).

**Seen** (2026-12-22, this branch's release build under `xprobe.py`, displays 331 and 332,
scale 2, the system's SDK 10.0.404 and roslyn-ls, nixpkgs' `ilspycmd` 9.1 on `PATH` but for the
first shot, a scratch `HOME`, `DOTNET_CLI_HOME`, `NUGET_PACKAGES` and a short `TMPDIR`; a
workspace of a C# library, an executable referencing it, an xUnit test project and an F#
library, restored offline):

| Surface | Fleet skin | tui skin |
|---|---|---|
| The five actions in Goto's Actions on a C# file | Seen | Seen (used) |
| A missing ilspycmd's notification with its link | Seen | Not seen (the same notification) |
| "Building <project>..." | Not seen (shot after) | Seen |
| IL of a nested type (`Circle+Ring`), the caret on its `.class nested` line, read-only card on a key | Seen | Seen (an F# module's IL at its `.class` line) |
| Decompiled C# of a type at its declaration, C#'s colours | Seen (C#) | Seen (an F# module, no server errors after the fix) |
| Go to Test from `Circle` to `CircleTests` and back, each at its type | Seen | Seen |
| Two tests found: the list, Enter opening the first | Seen | Seen |
| JSON pasted as classes (the `using` at the top, the classes after the type) and as records; one undo | Seen | Seen (records) |
| A stack trace's frames as links in the terminal, Ctrl+click opening `Program.cs` at 5:1 | Seen | Not seen |
| The same in a run tab (`dotnet run` of the program) | Seen | Seen |
| The same in the Tests tool's output (a failed xUnit test), a link wrapped over two rows, Ctrl+click opening `Circle.cs` at 14:1 | Seen | Seen (12:1 in the test file) |

**Choices made in the lane** (for the owner): the view builds the project first (stale IL is
worse than a second's wait); the IL and C# open as files in the cache, written again each time;
the views' documents go to no server; the paste uses `T[]` (no `using` for collections) and
System.Text.Json's attribute; the jump goes by file names, not `workspace/symbol`; the link form
is English only (a localized runtime's "Zeile", "ligne" are not read); `test_names` and
`output_links` are new pack fields rather than code.

**Left after these four**: rung 5's build feeding the views; an IL grammar (the IL is plain
text); a view following the caret (Rider's tool window) and "low-level C#"; go to definition
into a library from F# (FsAutoComplete gives nothing to decompile); a paste handler that offers
"as classes" when JSON is pasted into a C# file; Python's and Go's `test_names` (`test_{}`,
`{}_test`), not this lane's; localized stack frames; a Ctrl+hover form for the Tests tool's links
(the run tool's hovered colour is not drawn there); the jump inside one file holding a type and
its tests; the install link run against nuget.org from WEEP (the package was installed by hand
once).

### Rung 6: F# Interactive, EF, packages, the fix's preview

Built 2026-12-22 on `lane/dotnet6b` (from `main` at 24805e7), four of rung 6's items; the
sibling lane `dotnet6a` takes the other four (IL and decompiled C#, stack-trace links, paste JSON
as classes, the test-to-tested jump) and `dotnet5` rung 5. Checked against the .NET SDK 10.0.404
(F# Interactive 15.2.404), nixpkgs' `dotnet-ef` 10.0.2 and roslyn-ls 5.7.0-1.26220.12. Fleet
has none of these surfaces but the quick fixes' preview; Rider gave behaviour only (its live
lane: FSI's command line, "Send Line", the preview beside Alt+Enter).

**F# Interactive** (`weep-repl`'s `fsharp.rs` and `sentinel.rs`, the console of `repl_tool.rs`
with the language `FSHARP`). The Python console's crate made a second user's: what was
Python's in the view is now each language's row (`ReplLanguage`: its id, title, hint,
highlighting, `needs_more`, `next_indent`, `statement_at`, the way code from a file is sent,
the menu row and its action), and the workspace's actions are one set of functions over
`CONSOLES` (`workspace/repl.rs`), Python's ids and F#'s each a line on them.
- **The process**: `dotnet fsi --nologo --readline-` in the workspace's root, under the SDK the
  toolchain chose and WEEP's .NET environment (the `dotnet` row's), in a process group of its
  own. Rider runs the SDK's `fsi.dll --optimize+ --readline- --shadowcopyreferences-` (live);
  WEEP runs it through `dotnet fsi`, the same program, with its defaults.
- **No driver inside it** (Python's console runs one): F# Interactive is driven as it is. An
  entry is written with `;;` and followed by a **sentinel**, `let _ = eprintf ...; printf ...`,
  which prints the console's done frame (`frame.rs`'s mark) on both streams; the entry ended
  when both have shown it, so what it wrote to either came first. `let _ =` prints nothing of
  F# Interactive's own (seen: `do` and a bare `printf` print `val it: unit = ()`). Its `> `
  prompt is taken out where it stands next to a frame (`PromptFilter`), so a line printing
  "> " stays. Started, a prelude prints the ready frame: "F# Interactive 15.2.404.0 (.NET
  10.0.15)". An entry's status from its error stream: "- Interrupt" interrupted, "Stopped due
  to error" or `: error FS` an error, a warning alone fine.
- **Enter** runs an entry ending in `;;`; one inside brackets, a string or a `(* *)` comment, or
  whose last line ends in `=`, `->`, `<-`, a continuing operator or a block's word (`then`,
  `do`, `with`, ...) goes on; an entry of several lines goes on until a blank line (the offside
  rule leaves no other end). The new line's indent the last line's, four spaces more after an
  opener (estimate).
- **`weep/fsharp/interactive/send`** ("Send to F# Interactive" in an F# file's editor menu
  and in Actions): the selection, its common indent taken off, else the caret's line with the
  lines indented under it and the `[<...>]` lines above it (Rider sends the line alone; a
  binding's first line alone runs nothing). It is led by F#'s line directive `# <n>
  @"<file>"`, so an error names the file's own line (seen: `Lib.fs(7,17): error FS0039`,
  Rider's "errors mapped back to the file position"); the console shows the code without it.
  Sending one line does not send what it uses (as Rider's).
- **Ctrl+C** (`weep/fsharp/interactive/interrupt`): SIGINT to the group. F# Interactive stops a
  loop in managed code at once; a blocking call (a sleep, a read) it lets end first and then
  runs nothing more of the entry (seen; .NET aborts managed code only). **Restart** kills the
  group and starts it again. An exit says "Process finished with exit code N".
- `weep/fsharp/interactive/new-tool` and `jump-to-tool`, the tool "F# Interactive" in the `+`
  chooser and Goto's Tools: only where an F# file (or script) is (`pack::LANGUAGE_TOOLS`,
  `LANGUAGE_ACTIONS`); its process starts on one of these, never before.

**EF Core's commands** (`weep_run::dotnet::ef`, `workspace/dotnet_tools.rs`; rule 5: no
dialog). Eight actions, `weep/dotnet/ef/migrations-add`, `-list`, `-remove`, `-script`,
`database-update`, `-drop`, `dbcontext-list`, `-info`, titled "EF Core: ...". The project:
among those whose project file references a `Microsoft.EntityFrameworkCore*` package (read as
text), chosen in the prompt's list when there are several. The startup project: the project
itself when it is an executable, else the one executable that references it, else itself (the
prompt takes `--startup-project` too). Add Migration, Update Database and Generate SQL Script
ask their argument in the prompt, and whatever follows it goes to `dotnet-ef` as typed
(`Initial --context Blog --output-dir Data`): every option of the tool, no form to keep. Drop
Database asks in Fleet's confirm dialog and passes `--force` (without it `dotnet-ef` reads its
answer from a closed input and fails with a `NullReferenceException`, seen). Each runs as two
steps in a run tab: `dotnet build <startup> --no-restore`, then `dotnet-ef <command> ...
--project <p> --startup-project <s> --no-build --no-color` (`dotnet-ef`'s own build would
restore, and a command after `migrations add` needs the build to see the new migration, seen).
`dotnet-ef` is the project's local tool (`dotnet tool run dotnet-ef --`), else WEEP's own
install (`tools/dotnet-ef` since the join; the lane had `servers/dotnet-ef`), else `PATH`'s;
missing, it is said with its install lines and the link "Install into WEEP's folder", which
runs `dotnet tool install --tool-path tools/dotnet-ef dotnet-ef` on the click (decision 9).

**The packages' check** (`weep_run::dotnet::packages`; the tool `packages_tool.rs`, "NuGet
Packages"). `dotnet list <target> package` three times, `--vulnerable --include-transitive`,
`--deprecated`, `--outdated` (they exclude each other), each `--format json --no-restore`,
read as the SDK's JSON `version` 1. Only on the user's act (the tool's Check Packages,
`weep/dotnet/packages/check`) and only while `weep.nuget.registryLookups` is on in the user's
own settings; off, the tool says so with "Edit Settings File". The key is decision 8's, named
as rung 5's NuGet help will read it (added here as `weep_settings`' accessor; its settings row
is rung 5's, shown with the build tool). The target: the workspace's one solution (since the
join: rung 5's active solution, and the row a "Check Packages" click was on), else the
active file's project, else its one project, else the user's choice in the prompt. Rows, one
per project and package, worst first: the id and version, the project, then what was found
("High: GHSA-5crp-9r3c-p9vr · 13.0.4 available", "Deprecated (Legacy), use
Azure.Storage.Common", "transitive"); a click opens the reference's line in the project file,
else its `PackageVersion` in `Directory.Packages.props`. A project not restored is the
command's own words over the rows ("No assets file was found ... Run restore"). Vulnerable and
deprecated packages also go to the Problems tool, warnings on that line, source `NuGet`, a
vulnerability with NuGet's own audit code (`NU1901` to `NU1904`) and sentence; outdated alone
is not a problem. **The surface needs only a project or solution file**
(`PackagesTool::set_target`): the join should hang it beside rung 5's .NET build tool, as a
project or solution node's "Check Packages" opening this view, the tool `Tool::DotnetPackages`
kept or folded into the build tool's tool.

**The quick fix's preview over several files** (common code, `weep_lsp::preview::
preview_workspace_edit`, `editor/problems.rs`). Fleet's `show-quick-fixes-preview` already
showed the editor's own file's changed lines, the fix resolved first (`codeAction/resolve`)
when it came without its edit. Now every file the edit reaches is shown: the editor's file first
and bare when it is the only one, every other file under a heading of its path (an open
document's unsaved text, else the disk's); a created, renamed or deleted file is a heading
("Creates Lib2.cs"), and since WEEP applies text edits only, a last heading says the fix is not
applied. Rider's preview is a diff beside the menu; WEEP keeps Fleet's form (changed lines,
marked words) and adds the headings (estimates).

**Tests**: `weep-repl` (the sentinel's prompt filter, cut anywhere, the two streams' merge; F#'s
reading by hand; and against the real `dotnet fsi`: entries in one session, a function, a
compiler error and an exception said and the session living on, a sent line naming its file and
line, a loop interrupted, `exit 3`, a kill, input refused; Python's tests unchanged and
passing); `weep-run`'s `dotnet::ef` (ids, the projects and their startup, the program found as
a local tool, WEEP's or `PATH`'s, the two lines, the prompt's words; and against the real
`dotnet-ef` 10.0.2 on a SQLite project restored offline from `WEEP_TEST_EF_PACKAGES`: dbcontext
list and info, migrations add, list (after the build), script, database update, drop, migrations
remove) and `dotnet::packages` (the three reports and a problem as seen, rows joined and
ordered, the reference's line and central management; against the real SDK offline: a
folder source of three versions packed by the test, `--outdated` naming 2.0.0, an unrestored
project's words and nothing restored; and with `WEEP_NUGET_ONLINE=1`, run once here, against
nuget.org: Newtonsoft.Json 12.0.1 vulnerable and outdated, WindowsAzure.Storage 9.3.3
deprecated); `weep-lsp`'s `preview` (another file named, several files the editor's first, a
created file and the not-applied heading) and against roslyn-ls
(`roslyn_ls_previews_a_fix_in_another_file`: "Generate method 'Scale'" sent without its edit,
resolved, its preview "Shapes.cs" with the new method's lines added); the app's `pack.rs`
(`fsharp_interactive_waits_for_an_fsharp_file`: the console and EF Core's `weep/dotnet/ef/`
need an F#, or a C# or F#, file; since the join the packages' tool and `weep/dotnet/packages/`
come with a project or solution file too, as the build tool does), `packages_tool`'s words,
`dotnet_tools`' targets and audit codes. Run: `cargo test -p weep-repl` (the live part with a
scratch `HOME`, `DOTNET_CLI_HOME` and a short `TMPDIR`); `nix-shell -p dotnet-ef --run
'WEEP_TEST_EF_PACKAGES=<primed> <weep-run test binary> dotnet::'`; `nix-shell -p roslyn-ls
--run '<weep-lsp test binary> csharp::roslyn_ls_previews'`.

**What was fetched** (once, for this lane: a plain restore of public packages from nuget.org
into scratch folders, no credentials): Microsoft.EntityFrameworkCore.Sqlite and .Design 10.0.2
with their dependencies (41 packages, 298 MB; the restore said NU1903 for
SQLitePCLRaw.lib.e_sqlite3 2.1.11, a real transitive vulnerability); for the probe and the online
test Newtonsoft.Json 12.0.1 and WindowsAzure.Storage 9.3.3, and the three checks' answers.

**Seen** (2026-12-22, this branch's release build under `xprobe.py`, display 361, scale 2, the
system's SDK, nixpkgs' roslyn-ls and `dotnet-ef` on `PATH`, a scratch `HOME`, `DOTNET_CLI_HOME`
and `NUGET_PACKAGES`; a workspace of a C# console using a package from a local folder source,
an EF Core SQLite project and an F# library, restored offline; FsAutoComplete absent, so rung
1's notification came):

| Surface | Fleet skin | tui skin |
|---|---|---|
| Alt+Enter on `Shapes.Scale(2)` (CS0117): "Generate method 'Scale'" and its preview "Shapes.cs", lines 7 to 10 added | Seen | Seen (`── Shapes.cs`) |
| NuGet Packages with the lookups off: "Package lookups are off", Edit Settings File | Seen | Not seen |
| Check NuGet Packages from Actions: `App.csproj`, Weep.Fixture 1.0.0, "2.0.0 available"; the row's click opening `App.csproj` on its reference's line 9 | Seen | Seen (the list; the click not) |
| "Send to F# Interactive" in `Lib.fs`'s editor menu on `let total =`: the tool "F# Interactive", the binding's four lines sent, `Lib.fs(7,17): error FS0039` ('square' not defined, as Rider's) | Seen | Not seen |
| Entries typed: `let square x = x * x` (`val square: x: int -> int`), `square 7` (`val it: int = 49`); a loop interrupted by Ctrl+C ("- Interrupt") | Seen | Seen (the version line "F# Interactive 15.2.404.0 (.NET 10.0.15)", entries; not the interrupt) |
| EF Core's eight actions in Actions; Add Migration's prompt, "Initial": the run tab "EF Core: Add Migration" with the build and `dotnet-ef migrations add Initial ...`, `Migrations/` made; Drop Database's question | Seen | Not seen (the prompt and the run tab are the common ones) |

Not seen: vulnerable and deprecated rows on screen (they need nuget.org; tested online, the
screen kept offline), their problems in the Problems tool, a missing `dotnet-ef`'s
notification and install, an EF project chosen among several.

**Left**: a file operation in a fix (create, rename, delete) is shown and not applied (WEEP's
workspace edit applies text only; Roslyn's "Move type to file" needs it); F# Interactive: code
reading standard input (`stdin` is the entries' pipe; refused), an entry left inside an open
string or comment that swallows the sentinel (Restart frees it), the version line names
`dotnet` bare (the toolchain's path is not resolved for the line), project references sent
(Rider's "Send References"), debugging in FSI; EF: EF6,
`dbcontext scaffold`, the commands as run.json rows (a run tab's rerun repeats one), a
`--framework` for a multi-targeted project; packages: a vulnerable package's row in the
Problems tool while its project file is open (the document's own problems win there), the
check per framework, a source asking for credentials (NuGet's own providers, untouched), the
check on Windows and macOS; the quiet test (the join's). `quickFixes.preview.useRealDiff`
stays unread.

**Choices made here for the owner**: (1) F# Interactive through `dotnet fsi` as it is, with a
sentinel, not a driver script inside it (no file of WEEP's loaded into the user's session);
(2) "send line" sends the line with what hangs under it and its attributes, not the bare line
as Rider; (3) a line directive leads code sent from a file; (4) EF Core's commands as actions
with a prompt whose further words go to `dotnet-ef` as typed, not run.json rows or a form;
(5) a build with `--no-restore` before every EF command and `dotnet-ef --no-build`; (6) the
startup project guessed (itself, else its one executable referrer); (7) `dotnet-ef`'s install
folder `servers/dotnet-ef` beside the servers'; (8) the packages' list as a tool of its own,
"NuGet Packages", until the join hangs it on the build tool; (9) `--include-transitive` for
vulnerabilities only; (10) package problems as warnings with NuGet's audit codes, outdated
not a problem; (11) a multi-file preview in Fleet's changed-lines form with headings, not a
side-by-side diff.

### The join

Joined 2026-12-22 on `lane/dotnet-int` (from `main` at `24805e7`): the three lanes' trees
brought in one at a time, rung 5 first, each built and tested before the next, then made one
piece of work and closed as "When a phase 2 milestone ends" asks. The lanes' sections above
are kept as they were written, corrected only where the join changed a fact (marked "since
the join").

#### Conflicts, and how each was settled

- **`pack.rs`' `LANGUAGE_ACTIONS` and `hidden_language_actions`**: both rung 6 lanes had made
  "a start shows where *any* of its languages is" for themselves; 6a's form was kept. Rung 5's
  prefix `weep/dotnet/` (for `msbuild`) took in rung 6's actions, so a lone `.cs` file hid IL
  views: the prefixes are narrowed, one per group (`weep/dotnet/restore` and `dotnet/` by
  `msbuild`; `weep/dotnet/show-`, `weep/dotnet/ef/` by C# or F#; `paste-json-as-` by C#;
  `weep/fsharp/interactive/` by F#; `weep/dotnet/packages/` by any of the three).
- **Two files named `workspace/dotnet_tools.rs`** (6a's views and paste, 6b's packages and EF):
  6a's is now `workspace/dotnet_views.rs`, 6b's keeps the name and holds what both share (the
  tools' folder and install).
- **`keymap.rs`**: the unions of the lanes' ids and titles; the own-id count is 158.
- **`weep-run`'s `dotnet.rs`** module list, **`weep-settings`** (`weep_nuget_registry_lookups`
  written by two lanes), **`CLAUDE.md`'s one long line**, the rung table's row 6 and the
  lanes' sections in `docs/weep-ids.md`, `docs/fleet-probe.md` and `docs/tui-skin.md`: unions,
  the row and the accessor written once.

#### What was unified

- **One lookups key, one accessor, one rule.** `weep.nuget.registryLookups` is one settings row
  and one accessor (`weep_settings`' `weep_nuget_registry_lookups`, the user's own settings
  alone), read by the package help and by the packages' check
  (`the_check_and_the_help_go_by_one_key`). The check now follows the help's sources rule too:
  `dotnet list package` asks every source a project names, so a target whose `NuGet.Config`
  chain names another source, or lacks nuget.org, is refused whole
  (`weep_dotnet::nuget::feed`), said in the tool ("Another package source") and in a
  notification with the reason. The off state's words no longer promise other sources.
- **The packages' check hangs on the build tool.** A solution row (`.sln`, `.slnx`) and a read
  project row of the .NET tree have "Check Packages", last in their menus; it launches no run
  but a mark (`weep.dotnet-packages-check`, read in `workspace/cargo.rs` before a launch
  runs) that shows the tool "NuGet Packages" and checks that node. The tool stays a tool of its
  own (its rows need the room), offered wherever the build tool is.
- **The active solution** (`weep.dotnet.solution`, else the only one;
  `Workspace::dotnet_active_solution`) is the check's default target and gives EF Core its
  project list (the solution's projects, `weep_run::dotnet::solution::projects`), so a
  workspace of two EF projects and a solution of one asks nothing.
- **D.12's guard on every composed line that never restores**: `weep_run::dotnet::Line::command`
  goes through `line_environment`, so EF's build step, the IL view's build and
  `dotnet list package` (`sdks::target` now reads the verb `list`) run with the resolver off
  where a project names an SDK that is nowhere on the machine.
- **One folder and one routine for a .NET tool installed on a click**: `tools/<tool>` in
  WEEP's config folder (`weep_run::dotnet::tool_folder`, `tool_install_args`), `ilspycmd`'s as
  6a had it, `dotnet-ef`'s moved from `servers/dotnet-ef`; one notification form
  (`dotnet_tool_missing`, "<tool> is missing", the link, "Installing <tool>...", "Installed
  <tool>"). A language server's install stays in `servers/<row>`.
- **The Restore link** on two more not-restored notices: a test run's (the runner's `WEEP: `
  line reaches the workspace as `TestToolEvent::Said`; "The tests did not run") and the IL
  view's build's. Both through rung 5's `notify_restorable`.
- **Not unified**: the IL view still builds with rung 4's `-getProperty:TargetPath` line.
  Rung 5 evaluates nothing, so it knows no assembly path to hand the view; the view's build is
  the one place an assembly's path is asked of MSBuild.

#### What the passes found, and what was done

- `cargo clippy --workspace --all-targets`: no finding on a line the lanes or the join wrote
  (the 35 places it names are older code).
- `tools/windows/cross.sh check --workspace --all-targets` (which the lanes could not run; the
  rustc source was fetched into the join's own target folder): clean but for the app's one
  older warning.
- On a screen (below), found and fixed: the tui skin cut the refused state's title ("Not
  checked: another package", now "Another package source"); the Fleet skin's card cut a
  not-restored notice and a missing tool's install lines at three lines, losing what to do
  (both shown whole now, as a missing adapter's card); **the .NET tree's "active" note did not
  follow a choice until WEEP restarted** (rung 5's: a project already shown kept its old
  choices; `Project::choices_follow_settings`, true for .NET's, reads them from the settings
  at every read); **Ctrl+click on the second row of a wrapped link in a run tab did nothing**
  (6a's links in the run tool: both rows' elements had one id; the row's start is in it now).
  Each of the four seen fixed on a second build, in both skins where both had it.
- Found and left (the first two taken up on 2026-12-24, "What was left, taken up"): the tui
  Tests tool's "passed" over a run of no test, stale diagnostics after a restore, the default button of Drop Database's dialog.

#### What was tested, and against what

`cargo test --workspace`: 114 test binaries' results ok, 3410 tests passed, none failed, 2
ignored; `cargo fmt --all -- --check` clean. The tests against the real tools, each built
binary run under `unshare -rn` (no route out) with scratch homes and primed package folders,
all passed: `weep-dotnet`'s `tests/real.rs` (1), `weep-run`'s `dotnet` (64, one of them the
nuget.org check skipping itself without `WEEP_NUGET_ONLINE`; EF's against a SQLite project,
the packages' against a folder source, rung 6's `ilspycmd` tests with 9.1 and again with
11.3), `weep-repl` (36, F# Interactive and Python's), `weep-lsp`'s `csharp` (3), `fsharp` (7),
`preview` (11) and `tests/dotnet_tool.rs` (1), `weep-dap`'s `tests/dotnet.rs` (8),
`weep-format`'s `real_dotnet` (2), `weep-toolchain`'s `dotnet` (9). Versions: .NET SDK
10.0.404, roslyn-ls 5.7.0-1.26220.12, csharp-ls 0.24.0, FsAutoComplete 0.83.0, Fantomas 7.0.3,
netcoredbg 3.1.3-1062, dotnet-ef 10.0.2, CSharpier 1.2.6, ilspycmd 9.1 and 11.3.0.10298,
coverlet.collector 6.0.4, xunit 2.9.3, NUnit 5.0.0, MSTest 4.5.3.

#### What was seen

`xprobe.py` on Xvfb at scale 2, the release build, scratch homes; every WEEP under
`unshare -rn` but the three acts that are the user's own and need nuget.org (the two install
clicks, the packages' check with lookups on, after a restore by hand of a fixture naming
Newtonsoft.Json 12.0.1 and WindowsAzure.Storage 9.3.3).

| Surface | Fleet skin | tui skin |
|---|---|---|
| "ilspycmd is missing", the link clicked: "Installing ilspycmd...", "Installed ilspycmd", 11.3.0 in `tools/ilspycmd` | seen | the notification seen; the click once, in the Fleet skin |
| Show IL Code, Show Decompiled C# after the install | seen | seen |
| "dotnet-ef is missing", the link clicked: 11.0.1 in `tools/dotnet-ef`, no `servers/` folder; the command then runs its two steps | seen | the notification seen |
| EF Core: the argument's prompt, the run tab's two steps, Drop Database's dialog cancelled | the run tab | seen, all three |
| Two EF projects: a solution of one asks nothing; no solution, the prompt lists both | seen | seen |
| NuGet Packages: lookups off; a vulnerable row (High, GHSA-5crp-9r3c-p9vr) and a deprecated one; the same two in Problems (NuGet, NU1903; the deprecated one has no code) | seen | seen |
| "Check Packages" on a solution row and on a project row, each checking its node | seen | seen |
| Another source in `nuget.config`: the refused state and "Packages not checked" | seen | seen (the title cut: fixed) |
| The IL view on a project not restored: the failure with Restore | seen (cut: fixed) | seen |
| A test run of a project not restored: the tool's words, "The tests did not run" with Restore; the click restores offline; the tests then pass | seen | seen |
| "The run failed" with Restore (rung 5 had it in the Fleet skin only) | seen | seen |
| A version's completion in a project file from the local packages, lookups off; the hint "resolved: x" | seen | seen |
| roslyn-ls told another solution while it runs | seen | seen |
| The .NET tree, a solution's and a project's menus, a build's error in Problems (`dotnet`, CS0029), the Solutions list | seen | seen |
| A stack frame's link in a run tab, Go to Test or Tested Code, Paste JSON as Classes and Records, F# Interactive with an entry, a fix's preview over two files | seen | seen |

**roslyn-ls and the active solution** (watched live, 5.7.0): with two solutions and none
chosen WEEP says `project/open` with both projects; a choice says `solution/open` with the
chosen one, at once, to the running server; Close Active Solution says `project/open` again.
The server is not restarted (one start over the whole sequence), and it adds: after the switch
to `B.sln` a file of A's is still served as project A's. A file of B's opened as a loose file
under `A.sln` becomes B's project's when `B.sln` is chosen, without being opened again. A
trap for whoever repeats it: under `strace -f` roslyn-ls hangs on its second `didOpen`.

Not seen: "<tool> was not installed" (no failure was provoked); "Installing" and "Installed"
in the tui skin; the prompt's branch of the packages' target (several projects, no solution);
a package id's completion; anything on macOS or Windows (`docs/platform-checks.md`).

#### The quiet test

`quiet.py` with the join's release build beside `bfc6518`'s, 8 jobs, every WEEP under
`strace -f -e trace=execve`, with `dotnet` 10.0.404, roslyn-ls, netcoredbg, `dotnet-ef` and
`ilspycmd` on `PATH` (FsAutoComplete, CSharpier, Fantomas and csharp-ls as logging stand-ins,
never called): 59 scenes on each build, every play's exit 0. **The programs started are the
same set in both builds** (`bash`, `cargo`, `clear`, `dircolors`, `git`, `harper-ls`, `less`,
`ps`, `rust-analyzer` and its proc-macro server, `rustc`, `seq`, `sh`), the command lines
alike in every scene, **no .NET program in any**, the scratch NuGet folder empty. Of 425 shots
a build 378 are equal to the pixel; the 47 others are the per-build fixture path in a
terminal's prompt or a tooltip (22), work on `main` after `bfc6518` (the folded Markdown
link 8, the longer Settings list 8, the Plugins page's "Bundled 12" 3), cargo's and
rust-analyzer's timing (4, three of them equal in a replay) and the caret's blink (2). Nothing
of .NET is in any of them. The Settings list holds rung 5's row "Look up packages on
nuget.org" with the other packs' lookups rows.

**A solution and a project without a C# or F# file**, by hand under `strace` (`execve`,
`connect`): no `dotnet` and no other .NET program, no connection but local sockets, no hint on
the `PackageReference` line, the status bar unchanged. What shows: the build tool's tool named
"Cargo and .NET", its actions (the builds, the three solution ids, "Restore NuGet Packages"),
and since the join the tool "NuGet Packages" with its two actions. Nothing of rung 6's other
items is found in Goto. The quiet test ran on the build before the four fixes above; they
change no start and add no tool.

#### Left

- Everything in the lanes' own "Left" lists that the join did not take up: no MSBuild
  evaluation; `packageSourceMapping`; Fleet's
  dependency and new-project ids; an IL grammar; a view following the caret; EF6 and
  `dbcontext scaffold`; EF's commands as run.json rows; the check per framework; a file
  operation in a fix.
- The IL view's build is not rung 5's (above). The Restore link restores the project the
  notice names, not the solution.
- `.slnf` has no "Check Packages" (`dotnet list package` takes no filter file).
- `dotnet-ef` installed on the click is nuget.org's newest (11.0.1 on the day, against EF Core
  10.0.2: it worked); no version is pinned for either tool.
- Seen and not fixed, none of them the join's: a run tab's long command line is clipped under
  the Rerun button; the deprecated package's problem has no code; a failed IL build of a project never restored
  leaves `bin/` and `obj/` folders in it; the Fleet skin's cards cut any other long message at
  three lines without an ellipsis.
- macOS and Windows: nothing run; `docs/platform-checks.md`, "C# and F#, rungs 5 and 6".

#### For the owner

Each with what was built and a recommendation. The lanes' own lists are above ("Choices made
for the owner" under rung 5; "Choices made in the lane" and "Choices made here for the owner"
under rung 6); the ones worth a decision are gathered here with the join's.

The join's:

1. **A project file alone now brings the tool "NuGet Packages" and its two actions**, beside
   the build tool decision 6 allowed ("the build tool's tool and nothing else"). It follows
   from hanging the check on the tree; nothing runs or connects from it. Recommended: keep,
   as part of the build tool. The other way is to offer the tool only once "Check Packages"
   was pressed or a C# or F# file is present.
2. **The packages' check is refused for any other package source**, as the help is. The lane
   let `dotnet list package` ask whatever the project names once lookups were on.
   Recommended as joined: the key's words promise nuget.org. The cost is that a company feed
   gets no check from WEEP until `packageSourceMapping` is read.
3. **`tools/<tool>`** for `dotnet-ef` and `ilspycmd`, `servers/<row>` for servers alone.
   Recommended. A `servers/dotnet-ef` made by the lane's build on some machine is not looked
   in any more (no build with it was released).
4. **The active solution decides the check's target and EF's projects**, before the active
   file's project. So with a solution active, an EF command run from a file of a project
   outside it goes to the solution's project without a question. Recommended, as the builds
   go by it; the other way is the active file's project first.
5. **The guard on every `--no-restore` line** (EF's build, the IL view's, the packages'
   list). Recommended: one rule.
6. **`workspace/dotnet_views.rs`** as the name of 6a's file. No behaviour.
7. **Cards shown whole** for a not-restored notice and a missing .NET tool, as a missing
   adapter's. Recommended; the general three-line cut without an ellipsis is older and left.
8. **`Project::choices_follow_settings`**, a new method of the build seam (default false),
   to make the tree's "active" note follow the setting. Recommended over a special case in the
   app; a pack's build tool cannot set it yet (not in the WIT world).

From rung 5 (all recommended as built): the resolver's switch only where an SDK is missing;
no evaluation of WEEP's own; the active solution a workspace setting; one `weep.dotnet-build`
type with an `action`; `dotnet.build.restoreBeforeBuild` from the user's own settings alone;
no toolchain kind from a project file alone; any other source refusing the lookups whole; the
action titles WEEP's words; the Problems tool's source `dotnet`. **Its slip, as recorded**
("A slip, said plainly" under D.12): the first two runs of the resolver's experiment were on
the real network and sent two made-up SDK ids beginning with the project's name to nuget.org;
they were renamed `Example.*` and every later run was in a network namespace. Nothing to do
but know it.

From rung 6a (recommended as built): the view builds first; the IL and C# as files in the
cache that no server is told of; the paste's `T[]` and System.Text.Json attributes; the test
jump by file names; stack frames read in English only; `test_names` and `output_links` as
pack fields. To decide: whether the jump should ask the server (`workspace/symbol`) where
names fail.

From rung 6b (recommended as built): `dotnet fsi` as it is with a sentinel; "send line" with
what hangs under it; EF's commands as actions with a prompt, a build before each and
`--no-build`; the startup project guessed; `--include-transitive` for vulnerabilities only;
package problems as warnings with NuGet's codes; the multi-file preview in the changed-lines
form. **Drop Database's default button is Cancel** (the owner's choice, 2026-12-22:
`ConfirmDialog::focus_button`; every other dialog keeps Fleet's form, the action first under
the keys; built, not yet seen on a screen). To decide: EF's commands as run.json rows.

The owner on 2026-12-22, on the join's points: 1 (the NuGet Packages tool from a project file
alone), 2 (the check refused for another source) and 4 (the active solution before the active
file's project) stand as built.

### What was left, taken up (2026-12-24, `lane/dotnet-left`)

A pass over the "Left" lists above; each list says what remains. Linux only: SDK 10.0.404 (runtime 10.0.15), netcoredbg 3.1.3-1062, roslyn-ls 5.7.0-1.26220.12,
FsAutoComplete 0.83.0, F# Interactive 15.2.404.0, xunit 2.9.3 under Microsoft.NET.Test.Sdk
18.13.0. Nothing was fetched from nuget.org.

#### Built

- **A restore the server learns of.** roslyn-ls keeps a project's old errors after a restore: in
  the experiments they were still there after 24 s and 90 s, also when `project/open` was sent
  again. Told of `obj/project.assets.json` through a registered `didChangeWatchedFiles` it was
  right in 4 s, but WEEP does not tell servers of files other programs change. So a server that
  said a project is not restored is started again when a restore run from WEEP ends with exit 0
  (`weep_run::dotnet::restores` reads the run's line; `servers_after_restore`,
  `workspace/smart/projects.rs`), and only when the project it named is the one restored:
  the command names that project, or its `project.assets.json` (in its `obj`, or in the SDK's
  `artifacts/obj`) is there now, new or written since it was said (`restored_since`). A restore of
  another project restarts nothing. A server that said nothing keeps running. A restore typed in
  a terminal is not noticed. (Since `lane/csharp-watch`, the same day, roslyn-ls is told and is not
  started again: "The files roslyn-ls watches".)
- **F#'s not-restored notice.** FsAutoComplete says nothing of an unrestored project; its
  `fsharp/notifyWorkspace` names the project and its package references, and
  its `RestoreSuccess` is `true` either way. The row's `project_said` reads the notification:
  no `obj/project.assets.json` beside the project and no package reference in the message is a
  project not restored, said once with the Restore link. The package list keeps a project
  restored elsewhere (`UseArtifactsOutput`) from being said.
- **MSBuild's `file(line,col)` is a link** in run, debug and Tests output and the terminal: the
  second of the C# and F# rows' `output_links`.
- **Package help in `Directory.Packages.props`, `Directory.Build.props` and
  `Directory.Build.targets`** (`manifests_beside` of the row `msbuild`), only while a project or
  solution file is there too.
- **`DOTNET_CLI_HOME`** is read before `HOME` for the user's `NuGet.Config` (`nuget.rs`) and the
  packages folder (`sdks.rs`), as `dotnet nuget config paths` and `dotnet nuget locals` do. Not
  on Windows, where it was not checked.
- **A `TMPDIR` that is gone** is replaced by WEEP's short one: `dotnet build` of an F# project
  dies in MSBuild under it.
- **The tui Tests tool says "no tests"** over a run that ended well and ran none.

#### Tested

`weep-dap/tests/dotnet.rs` (9, against netcoredbg): stopping a debugged `dotnet test` ends the
run and its test host, and closing an attached session leaves the program running.
`weep-lsp`'s `a_project_loaded_without_its_restore_is_said` against FsAutoComplete. Unit tests
beside each of the rest.

#### Seen

- **Stop** on a debugged test, both skins: `dotnet test`, the VSTest console, the test host,
  netcoredbg and its watcher were there at the breakpoint and gone 4 s after Stop (the debug
  toolbar's in the Fleet skin, the run tab's in the tui one). A quit at the breakpoint ends them
  too. Attach by pid to a program started outside WEEP, then Stop (tui): netcoredbg gone, the
  program still printing.
- **The notices' Restore link**: Roslyn's in the Fleet skin, FsAutoComplete's in both. After
  the click FsAutoComplete was right within 15 s; Roslyn took between 48 s and 2 min to load
  the five-project folder again on a loaded machine.
- **F# Interactive in the tui skin**: a send moves the caret to the next declaration; Tab puts
  spaces and asks nothing; Up recalls, in a second console too, from
  `console-history/fsharp/<workspace>-<hash>.txt`. What is typed while an entry runs (an
  answer to `Console.ReadLine`, which WEEP cannot tell from code) is in no history, as in
  Python's console (`docs/python.md`, "The history kept between runs").
- The MSBuild link in both skins (Ctrl+click tried in the tui one); a completion of a
  `PackageVersion` in both; "no tests"; an F# program run from a WEEP whose `TMPDIR` was
  deleted.

#### Left after it

- ~~A restore run in a terminal or by another program; roslyn-ls told of changed files instead of
  started again.~~ Built: "The files roslyn-ls watches". Left for FsAutoComplete.
- An offered F# row's icon is C#'s (rung 2's: the views get the run type alone).
- `globalPackagesFolder` and `packageSourceMapping` of a `NuGet.Config`.
- The owner's: Razor (D.1) and C# Interactive (D.4). Not checked: Blazor WebAssembly (D.5) and
  an MSBuild server (D.6; it needs a fetch).

### The inheritance marks (2026-12-24, `lane/csharp-marks`)

The gutter's marks (implemented, overridden, implements, overrides) and Fleet's `go-to-sub` and
`go-to-super` on a C# file, through the common code of M12; `weep_syntax`'s `dotnetrelations.rs`
says which declarations are asked about. F# has none: FsAutoComplete answers no type hierarchy
(decision 2).

**What the servers answer** (asked first, one name at a time, then kept as the live test
`csharp_servers_answer_the_marks` in `weep-lsp`; roslyn-ls 5.7.0, csharp-ls 0.24.0):

| Asked | roslyn-ls | csharp-ls |
|---|---|---|
| Implementation on an interface | every class, struct and record that has it, through every level, a partial type once a part; not an interface that extends it | the same |
| On an interface's method, property, indexer, event, `static abstract` method, a default body | what implements it, explicit implementations and a record's parameter among them, an abstract one left out for those below it | the same, but for the overrides below the first |
| On a class, an abstract or virtual member | the classes below it, the overrides, each overload its own | nothing |
| On a name with nothing below | the name itself (a partial type: all its parts) | nothing |
| The hierarchy, from a type's name | supertypes and subtypes, one item a partial type (the part with the base list); no type of the runtime | the same, an item a part, and the runtime's types as `csharp:` documents |

So under csharp-ls a class and its members get no mark downwards; upwards both give the same.

**The rules**, where C# says more than a name (`Reach`): a member written `override` is looked
for in the classes above only, `double IShape.Area()` in the interface it names only, any other
only when public and in the interfaces only, and not past a base class that already has it (a
record's parameter repeated from its base record is none); overloads by their count of
parameters. A `sealed` or `static` member and a member of a `sealed` class or a struct has
nothing below it; a `static` class and an enum take no part; a `new` member stands for no
other. A part of a `partial` type without a base list is asked about as the one with it. A
partial type's own other part is no subtype of it (`Declaration::parts`).

**Tested**: the declarations and the rules (`weep-syntax`, `tests/dotnet.rs`: file-scoped and
braced namespaces, nested, generic, partial, sealed, static, `#if`), the marks both ways
against both servers.

**Seen** (`xprobe.py`, a scratch project of two files): with roslyn-ls in both skins the marks
both ways, the tooltips ("Has 5 implementations. Click to list them", "Overrides public virtual
string Label => "base""), a click to one target and to five, an upward click, the marks coming
by themselves once the project is loaded, the Hierarchy tool on an interface, a class and a
struct, opened, switched, and a row opened. With csharp-ls in the fleet skin the marks, the list
and the hierarchy with `IDisposable` in it. Mended by this look: a row of the Hierarchy tool,
and `go-to-super` on a type, that is a document of the server's own (`csharp:`) did nothing; it
opens as a declaration there does, and its tooltip gives the document's name in place of the
whole address.

**Left.** A member that implements the runtime's or a package's interface (`Dispose`) gets no
mark, neither server giving a file. Under roslyn-ls a member of a class whose base is partial is
not found when it stands in the part without the base list. Two overloads of one count of
parameters: the upward mark goes to the first. A line with a mark each way shows the downward
one, as every language's. Not looked at: C# in a `.razor` file (no marks), a large solution.

**Found on the way: roslyn-ls watches the whole file system.** Mended the same day: the next
section.

### The files roslyn-ls watches (2026-12-24, `lane/csharp-watch`)

**Why.** For a client that does not declare `workspace/didChangeWatchedFiles`, roslyn-ls
5.7.0 says "We are unable to use LSP file watching; falling back to our in-process watcher", and
that watcher asks for the root of the disk with everything below it: its first
`inotify_add_watch` is on `/` (seen under `strace`). The project load waits for it. What it
wants is small. Offered the capability it registers, for each project, the sources under the
project's folder (`**/*{.cs,.razor,.cshtml}`, twice), the project file,
`obj/project.assets.json` and `obj/Debug/net10.0/<project>.GeneratedMSBuildEditorConfig.editorconfig`;
and outside the workspace the SDK's `packs`, two `/usr` folders and `~/.nuget/packages`
(`**/*.dll`), an SDK `.globalconfig`, analyzers and each package's assembly. All are patterns
relative to a folder, whether or not the client says it reads those.

**Measured** the same way before and after: a solution of two small projects, restored, a scratch
`HOME`, no network, the machine otherwise at a load of 10 to 20 of its 128 threads; one run each.

| | Before (its own watcher) | After (WEEP's) |
|---|---|---|
| inotify watches (`/proc/<pid>/fdinfo`) | 3,582,033 | 0 |
| The projects loaded | 83.9 s | 2.8 s |
| The first hover that knows the other project's type | 85.6 s | 4.3 s |
| Processor time by that hover | 133 s | 7 s |

The watches count against the user's one limit (4,194,304 here). A second roslyn-ls started
beside the first got `ENOSPC` on its first watch, and so would any other program of the user's
that watches files. In the app the solution was loaded 3.3 s after the server started, with no
inotify watch in WEEP or any process below it.

**Built.** `watched_files = true` on the row `roslyn`. What a server registers is compiled in
`workspace/smart/watched.rs` (moved from `frameworks.rs`), and what WEEP tells comes from:

- the index's difference: files created, deleted, renamed (now read off the main thread);
- a save or a reload in WEEP, at once;
- a look on the disk poll, off the main thread (`weep_search::followed`): a `stat` of every file
  of the index a watcher names, so that a closed file another program wrote is told; and of each
  file a server names exactly though the index leaves it out, there or not yet
  (`obj/project.assets.json`). In that file's folder, where the index does not walk it (`obj`),
  the files the watchers name are followed too: a source file a build generates there is
  compiled and only a pattern names it. A folder of more than 2,000 entries
  (`MAX_WALKED`) is not walked. The next look waits fifty times what the last took, a
  second at least: 2,000 files take 4 ms, 20,000 take 44 ms (a look every 2.2 s), 100,000 take
  0.23 s (every 11.5 s), measured in a release build.

After a change is told, the open files' diagnostics are asked again of a server that answers for
them, and what it had published by itself is dropped: csharp-ls publishes an open file again when
another is deleted and not when it is back.

**Restore.** roslyn-ls takes up a restore by itself now, one run in a terminal too: told of
`project.assets.json` it loads that project again in 1.2 to 1.6 s. So a restore run from WEEP no
longer starts it again; where it had named other projects that are still not restored, the next
one is said with its Restore link (the start-again used to bring that). `servers_after_restore`
still starts a server again where it does not hear of the restore: **FsAutoComplete**, which
registers nothing, and roslyn-ls for a project whose `obj` lies outside the workspace or at a
place set by `BaseIntermediateOutputPath`.

**Not followed**, and dropped when a server asks: every folder and file outside the workspace.
So an SDK or a package changed in place under a running server, and a `Directory.Build.props`
above the workspace, are seen at the next start (a restore that brings another version of a
package is seen: the assets file changes). Inside it: a git-ignored folder in which no file is
named exactly (a source folder that git ignores), and what lies behind a link.

**The other servers**, each run with and without the capability on a small project:

| Server | Registers when offered | Watches by itself otherwise | WEEP |
|---|---|---|---|
| roslyn-ls 5.7.0 | as above | the whole file system | on |
| csharp-ls 0.24.0 | `**/*.{cs,cshtml,csproj,sln,slnx}` | nothing: a file another program changed was not seen in 40 s | on (the same row): seen in under a second, a project file in 7 s |
| basedpyright 1.39.3 | everything (`**`), the interpreter's library | nothing: a module created outside was not found in 12 s | on: 0.2 s (`docs/python.md`) |
| Ruff 0.15.14 | `ruff.toml`, `.ruff.toml`, `pyproject.toml` | nothing: a changed line length was not read in 12 s | on: at once |
| Tailwind's 0.14.29 | its globs | its own watcher | on before; hears of closed files changed too now |
| FsAutoComplete 0.83.0 | nothing | 2 watches | off |
| Svelte's 0.17.31 | sources, `json` | 7 watches, both changes tried seen | off: no gain |
| jdtls 1.58.0 | 10 (sources, Gradle's and Maven's files, folders of its own) | nothing | on since `lane/jdt-go-watch`: 0.6 s, a Gradle file 5 s (`docs/java.md`) |
| gopls 0.22.0 | `**/*.{go,mod,sum,work}` | nothing | on since `lane/jdt-go-watch`: 1.1 s (`docs/go.md`) |
| rust-analyzer 2026-12-07 | sources, `Cargo.toml` and `Cargo.lock`, `rust-analyzer.toml` | its sources' folders (20 to 40 watches on a small project, 261 on WEEP's own tree) | off: no gain, a file or a `Cargo.toml` changed outside seen in 0.6 s either way |
| harper-ls 2.3.0 | deletions of any file, offered or not | nothing | off |
| vtsls 0.3.0 | nothing | 8 watches | off |
| clangd 21.1.8, the HTML, CSS, JSON and ESLint servers | nothing | nothing | off |

Vue's and Astro's
servers did not start in the probe, and kotlin-lsp and Jig's were not at hand: not known.

**Tested.** `csharp_servers_follow_the_files_they_are_told_of` (`weep-lsp`, against roslyn-ls
and csharp-ls): created, changed, deleted, no inotify watch, and for roslyn-ls a restore; by a
script against both servers also a rename, a project file edited, a restore with a package from
a local folder. Unit tests in `followed.rs` and `watched.rs`.

**Seen** in the app, each change made by another program with only `Program.cs` open: with
roslyn-ls (Fleet's skin) `Helper.cs` deleted, created, changed and renamed, `App.csproj` edited,
a restore outside, a generated `obj/gen/Gen.cs` changed, and WEEP's own Restore for two projects
in turn with the one server; with csharp-ls (tui skin) deleted, created and changed. The
notification went out 0.1 to 1 s after the change.

**Left.** csharp-ls takes some 7 s to load a changed project file again and says nothing when
done, so an open file's errors follow at its next edit or save, and it names no
`project.assets.json`: after a restore it needs the project file touched, or Smart Mode turned
off and on. Not checked: Windows and macOS (roslyn-ls' own watcher there), a large solution, a
gRPC project itself (the generated file above stood for one), roslyn-ls 5.8 and 5.13.

## What makes the tools show

**Decided (rule 4)**: nothing of C# or F# shows or runs until a file of theirs is in the
workspace. **Recommended**, by the precedents: a manifest alone brings its build tool's tool
and nothing else (a `Cargo.toml` the Cargo tool, a `package.json` npm's, a `CMakeLists.txt`
CMake's and no clangd), while a configuration file with no build tool brings nothing (a
`pyproject.toml` alone brings nothing of Python). So:

| Thing | Shows or runs when (recommended) |
|---|---|
| The .NET build tool's tool, `weep/build/*` and Fleet's `dotnet/solution/*` in Goto and the keymap; reading the solution and project files | A `.sln`, `.slnx`, `.slnf`, `.csproj` or `.fsproj` in the index or root folder, never under what git ignores |
| Package help in `Directory.Packages.props`, `Directory.Build.props` and `.targets` (the row's `manifests_beside`) | One of the files above is there too: alone they bring nothing |
| The tool "NuGet Packages" and `weep/dotnet/packages/*` (rung 6, as joined) | The same files, or a C# or F# file: the packages' check is the build tool's "Check Packages". It runs nothing until Check Packages is pressed, and then only with `weep.nuget.registryLookups` on |
| `weep/dotnet/restore` | A solution or project file (the build tool's own) |
| IL and decompiled C# (`weep/dotnet/show-*`), EF Core's commands (`weep/dotnet/ef/*`) | A C# or F# file in the index |
| Paste JSON as Classes | A C# file in the index |
| F# Interactive (the tool, `weep/fsharp/interactive/*`) | An F# file in the index; `dotnet fsi` starts when the tool is opened or code is sent |
| The C# or F# row: the toolchain item, the "Toolchains" rows, the Settings page; reading the `dotnet` installs; `global.json` read | A C# or F# file in the index |
| `dotnet --version` (the toolchain's probe) | Smart Mode on with a C# or F# file present, or the selector opened |
| roslyn-ls (or csharp-ls), FsAutoComplete | A file of theirs opened in an editor with Smart Mode on |
| Tests, `weep/tests/*`, Coverage | A C# or F# file present (their runner is the language's, as Python's) |
| Run icons on entry points, tests, launch profiles | A file of theirs opened; nothing started |
| `dotnet msbuild -getProperty/-getItem` | Never by itself. Rung 5 reads the solution and project files as text and runs no evaluation of its own; the one `-getProperty` WEEP composes is the debug build's (rung 4), the user's act |
| `dotnet build`, `run`, `test`, `watch`, `fsi`, `restore`, netcoredbg | The user runs, builds, tests, debugs or restores |
| Memory, Disassembly, data breakpoints | Not in a folder whose every language with an adapter is .NET's |

A `global.json`, `Directory.Build.props`, `Directory.Packages.props`, `NuGet.Config`,
`.editorconfig`, `launchSettings.json`, `dotnet-tools.json`, `bin/` or `obj/` alone brings
nothing. **Decided by the owner (2026-12-20), as recommended:** a project or solution file alone brings the
build tool's tool and nothing else, as `package.json` and `CMakeLists.txt` do, though a
repository of another language often holds a small .NET project. Since the join the
packages' tool comes with it (the build tool's row action needs it): a second thing a project
file alone brings, listed for the owner in "The join".

## The network

**Decided (rule 4)**: nothing of the pack reaches the network by itself, NuGet restore
included: it is the user's click only.

What of `dotnet` reaches the network by itself, and how WEEP keeps it from happening unasked
(**recommended**; the flags checked against SDK 10.0.404's help, the variables recalled):

| What goes out | When | WEEP's guard |
|---|---|---|
| NuGet restore, implicit | `dotnet build`, `run`, `test`, `watch`, `publish`, `pack` and `list package` restore first (each has `--no-restore`; `run`, `test`, `publish`, `pack` with `--no-build` imply it) | Every command line WEEP composes carries `--no-restore`. A build that fails for want of a restore (`NETSDK1004`, the assets file missing) is said with a **Restore** offer: `dotnet restore <sln or proj>` on the click. Fleet's `dotnet.build.restoreBeforeBuild`, read from the user's own settings only (never a workspace's), lets builds restore |
| Telemetry | Every `dotnet` command unless opted out | `DOTNET_CLI_TELEMETRY_OPTOUT=1` on every .NET process WEEP starts; roslyn-ls's `--telemetryLevel` stays at its default, off (checked) |
| Workload update checks | The CLI's background check for workload manifests | `DOTNET_CLI_WORKLOAD_UPDATE_NOTIFY_DISABLE=1` |
| Template update checks | `dotnet new` from a template package | `--no-update-check` (checked) |
| Project SDKs from NuGet | MSBuild's NuGet SDK resolver, when a project names an SDK the install lacks (or `global.json`'s `msbuild-sdks`), at evaluation: so possibly in `dotnet msbuild -getProperty` and in a server's load (recalled) | **Determined at rung 5 (D.12, by experiment on SDK 10.0.404 under `strace`)**: the resolver does connect to the feed, in `dotnet msbuild -getProperty` and so in every evaluation, whatever `--no-restore` says; an SDK already in the global packages folder is resolved with no connection. `MSBUILDDISABLENUGETSDKRESOLVER=1` (the value must be `1`) stops it, and with it the SDKs already restored. So WEEP sets it on a command line it composes with `--no-restore` (run, test, watch, build, clean, pack, the debug build, the coverage run) **only while** a project the line stands for names an SDK that is neither the install's nor in the global packages folder (`weep_run::dotnet::sdks`, read from files); the build then fails in MSBuild's words, said with the Restore offer. A restore never gets it. The servers keep rung 1's dead proxy |
| Source Link sources | A server's "go to definition" into a library may fetch the library's sources (recalled: the C# extension's `dotnet.navigation.navigateToSourceLinkAndEmbeddedSources`) | Off unless a `weep.` key; decompiled source instead (local) |
| A restore roslyn-ls would run | When it loads an unrestored project it runs `dotnet restore` itself (seen, 5.7.0); it asks the client nothing | `projects.dotnet_enable_automatic_restore` false in its row's defaults: it then says so in its log, which WEEP says to the user; the Restore offer is rung 5's |
| `#r "nuget: ..."` in an F# script; `#:package` in a file-based program | When the user runs it | The user's run reaches what it reaches; WEEP adds nothing |
| nuget.org lookups for the manifest help | Typing in a project file | `weep.nuget.registryLookups`, default off (decision 8) |
| `dotnet list package --vulnerable`, `--deprecated`, `--outdated` (the package sources' data) | The NuGet Packages tool's Check, or `weep/dotnet/packages/check` (rung 6) | `weep.nuget.registryLookups` in the user's own settings; off, nothing runs and the tool says so. Each with `--no-restore` under the resolver's guard. Since the join only for a target whose `NuGet.Config` chain names nuget.org alone (the package help's rule, `weep_dotnet::nuget::feed`): `dotnet list package` asks every source the project names, so another source refuses the check whole, said in the tool and a notification |
| `dotnet-ef`'s commands | The user's EF Core action (rung 6) | The build before them carries `--no-restore` (since the join under the resolver's guard, as every line `weep_run::dotnet::Line::command` makes), `dotnet-ef` gets `--no-build`; what the command does to a database is the user's act |
| Installs | The user's click | `dotnet tool install --tool-path` into WEEP's folder (decision 9: a server into `servers/<row>`, `ilspycmd` and `dotnet-ef` into `tools/<tool>`), netcoredbg's pinned archive (decision 3) |

Also set on .NET processes WEEP starts: `DOTNET_NOLOGO=1`; `DOTNET_GENERATE_ASPNET_CERTIFICATE=false`
(recalled; the first run otherwise makes a development certificate). A row of WEEP's types or
Fleet's gets them; a `command` row and the terminal are the user's own. No test of WEEP's
reaches the network: test packages come from a variable naming a local folder, as
`WEEP_TEST_NPM_INSTALL` and `WEEP_NPM_ONLINE` gate the web pack's.

## Environment notes from the live lane

- **The 108-byte Unix socket path.** .NET's named pipes are Unix sockets at
  `$TMPDIR/CoreFxPipe_<name>`; Linux allows 108 bytes in a socket's path (macOS 104). Under the
  probe's deep scratch `TMPDIR`, every .NET process Rider launched for debugging died in Hot
  Reload's startup hook (`02-live.md`, preamble and 1.4). The web pack met the same with
  js-debug (`docs/web/closing.md`). WEEP: start roslyn-ls on `--stdio` (not `--pipe`) and
  netcoredbg on its pipes; hand .NET processes a short `TMPDIR` of WEEP's own (under
  `/tmp`) when the inherited one would pass the limit, or at least say so; run the pack's tests
  under a short `TMPDIR`. MSBuild's worker nodes talk over such pipes too (recalled).
- **Hot Reload's startup hook.** Rider arms Hot Reload on every debug start: a delta applier as
  `DOTNET_STARTUP_HOOKS`, `DOTNET_MODIFIABLE_ASSEMBLIES=debug` and the pipe's name in
  `DOTNET_WATCH_HOTRELOAD_NAMEDPIPE_NAME`, the same mechanism as `dotnet watch`. WEEP sets none
  of them on a debuggee: Hot Reload is the `dotnet watch` row's, asked for.
- **The system SDK.** Rider ran everything the user's code touches (MSBuild, test hosts, F#
  Interactive, the debuggee's `DOTNET_ROOT`) on the machine's SDK, its bundled runtime only
  for its own workers: the toolchain kind (decision 7) does the same with one install.
- **First use writes into the home folder.** `dotnet`'s first run writes sentinels under
  `DOTNET_CLI_HOME` (or the home), `.templateengine/` and the tools' path marker (seen with a
  scratch home on 2026-12-20). The pack's tests run with a scratch `DOTNET_CLI_HOME` and
  `NUGET_PACKAGES`, as the probe's harness did.
- **FsAutoComplete's state folder** defaults to the working folder (decision 2); WEEP gives it
  one in its cache ("Rung 1: F#'s server").
- **What Rider writes into a solution** (`.idea/.idea.<Solution>/`, `*.sln.DotSettings.user`,
  `obj/rider.project.restore.info`): WEEP writes none of it; restore's own `obj/` files are
  the user's restore's.
- **The decompiler's licence notice** Rider shows while debugging: roslyn-ls and csharp-ls ship
  ICSharpCode.Decompiler (MIT) inside them; no notice is needed for WEEP's decompiled view.

## Ids

**Fleet's, to take** (rule 1): the 26 `dotnet/*` actions (mapped in the probe's synthesis;
`dotnet/invalidate-resharper-caches` and `dotnet/open-backend-log-configuration` name the
engine and have no open meaning), the 6 keys `dotnet.dotnetCli`, `dotnet.msbuild`,
`dotnet.build.parallelProcessCount`, `dotnet.build.restoreBeforeBuild`,
`dotnet.autoFocusSolutionView`, `dotnet.autoSpawnSolutionView`, and the run.json types
`dotnet`, `dotnet-launch-settings`, `dotnet-test-experimental`. Absent: `dotnet.useDotSettings`,
`dotnet.modernQuickFixes`, `dotnet-unity-attach`.

**WEEP's own, likely** (to be fixed in the lanes and listed in `docs/weep-ids.md`): settings
prefixes for the servers' sections (`weep.roslyn.*`, `weep.csharp-ls.*`,
`weep.fsautocomplete.*`), `weep.nuget.registryLookups`, run types for F# scripts, file-based
programs and `dotnet watch` (rung 2: `weep.dotnet-fsi`, `weep.dotnet-file`,
`weep.dotnet-watch`, and the toolchain kind `dotnet`), the folders `servers/<row>` and
`adapters/netcoredbg` (rung 4: `adapters/netcoredbg/3.1.3-1062/`, the adapter name
`netcoredbg`, the cache file `dotnet-debug/build-<pid>-<n>.json`; no action id or setting).
Rung 5: the build tool `dotnet`, the language row `msbuild`, the run type `weep.dotnet-build`,
the settings `weep.dotnet.solution` and `weep.nuget.registryLookups`, the action
`weep/dotnet/restore`, the cache folder `nuget/`; Fleet's ids taken at rung 5 are listed in
"Rung 5: build". Rung 6: the actions `weep/dotnet/show-il-code`, `show-decompiled-code`,
`paste-json-as-classes` and `-records`, `weep/goto-test`, `weep/fsharp/interactive/*`,
`weep/dotnet/ef/*` (eight), `weep/dotnet/packages/check` and `jump-to-tool`; the cache folder
`decompiled/`; the join's folder `tools/<tool>/` and the mark `weep.dotnet-packages-check`.
The app's own ids count 158 after the join (`keymap.rs`' test).

## Not determined

To settle before the rung that needs it:

- How many of the ~620 C# inspections outside the compiler's warnings and Unity's have a `CA`,
  `IDE` or analyzer-package twin, and how many of the ~356 context actions a Roslyn one (an
  id-by-id mapping of the probe's `raw/static/inspections-csharp.tsv`; a fixture per action).
- ~~Whether roslyn-ls lets a client answer its "..." refactorings' options (D.2).~~ It does not:
  its defaults are applied (2026-12-24).
- ~~roslyn-ls's settings sections, its restore request, its metadata URIs, its choice among
  several solutions under `--autoLoadProjects`~~ (settled at rung 1, "Rung 1: C#'s server");
  its workspace diagnostics (seen offered, not asked).
- netcoredbg's `justMyCode` and step filtering (rung 4: sent, `enableStepFiltering` on;
  whether `justMyCode` applies on an attach not determined), return values, `DebuggerDisplay`
  (not checked); per-type exception breakpoints: none (`supportsExceptionOptions` false in
  3.1.3).
- ~~`dotnet test`'s TRX and console lines in practice, `--list-tests`, Microsoft.Testing.Platform
  (rung 3; needs test packages from a local feed).~~ Settled at rung 3 ("Rung 3: tests").
- ~~MSBuild's NuGet SDK resolver and the network (rung 5); whether the SDK 10 test templates
  reference coverlet's collector.~~ Settled at rung 5 ("Rung 5: build").
- ~~Which of csharp-ls, FsAutoComplete, CSharpier, Fantomas and roslyn-ls install as .NET tools
  (decision 9).~~ Checked 2026-12-20: all five ("Rung 1: the shared .NET plumbing", "nuget.org").
- Razor's three routes (decision 10).
- `vsdbg`'s licence text, read by the owner once.

## Out, and why

Groups A to C of the list above: what needs ReSharper's engine (rule 3), what only
JetBrains' own tools do, and what the roadmap and its rules leave out (the game engines, the
designers, Windows- and Apple-only targets, the cloud, wizards and a project tree, restore and
downloads unasked). The roadmap's entry already named Unity, Unreal, Godot, the XAML preview,
dotTrace, dotMemory and dotCover.
