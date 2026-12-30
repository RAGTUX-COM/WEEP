# What to look at on Windows and on macOS

The packs were built and seen on Linux. On Windows and macOS CI runs the library tests (on
Windows not weep-dap's tests against a real adapter) and nothing has been looked at. This is
the list that closes "unseen" for the databases, web, C and C++, Python and packs work: each
item an action and what should be seen. Where it is not, note what was seen instead, beside
the item.

What was done from Linux (2026-12-13), so it is not looked for again: the whole workspace,
the app with gpui included, type-checks for `x86_64-pc-windows-gnu` and clippy finds no error
there (`tools/windows/cross.sh`); the gpui-free crates type-check for `aarch64-apple-darwin`;
the Windows-only tests of the Job Object, the named pipe and the formatter's job passed under
Wine, which is not Windows.

Use a release build (`tools/windows/package.ps1`, `tools/macos/package.sh`) and a scratch
config folder: `WEEP_CONFIG_DIR` set to an empty folder.

## Under Wine (2026-12-20)

From Linux, `main` at `95fd85b` (C and C++'s rungs 2, 3 and 5, the Python pack, the databases'
revisit and the packs merged) and the lane `win-cross` on it. Wine is not Windows: a test that
passes there says the code compiles and its logic holds with Windows' paths, `cfg(windows)`
and Win32 as Wine has them; nothing about Windows' own behaviour.

- `tools/windows/cross.sh check --workspace --all-targets`: compiles, the app included.
  `tools/windows/cross.sh clippy --workspace --all-targets`: no error; its warnings are those
  Linux's clippy (1.100) gives too, but for two Windows-only ones, fixed.
- `tools/windows/cross.sh test -p weep-toolchain -p weep-cmake -p weep-run -p weep-dap
  -p weep-lsp -p weep-plugin -p weep-pack -p weep-pack-index -p weep-db -p weep-mcp
  --no-fail-fast` (libraries and integration tests):

| Crate | Passed | Failed, and why |
|---|---|---|
| weep-toolchain (lib; Python's 16 tests among them) | 53 | 1, Wine's: `rust::this_machines_toolchains` (no Rust in the Wine prefix) |
| weep-cmake (lib, `tests/real.rs`) | 28, 3 | none |
| weep-run (lib) | 171 | 2, Wine's: `testing::tests::a_build_that_fails…` and `…reports_as_text_without_a_helper` start `cargo` |
| weep-dap (lib, `js`, `lldb`, `python`) | 82, 14, 20, 12 | 1, Wine's: `adapters::the_path_lookup_finds_a_program` looks for `cargo` |
| weep-lsp (lib) | 164 | 3, Wine's: `servers::cargo_is_on_the_path`, `…launch_arguments…`, `…a_row_without_a_toolchain…` look for `cargo` |
| weep-plugin (lib, `host`, `seams`) | 8, 23, 5 | none (`host`'s `echo` and `sleep` tests skip without those programs) |
| weep-pack (lib, `reload`) | 38, 1 | none |
| weep-pack-index (lib, `server`) | 6, 5 | none |
| weep-db (lib, `ddl`, `drivers`, `edit`, `files`, `hints`, `mysql`, `postgres`) | 255, 3, 33, 3, 6, 3, 1, 1 | none |
| weep-mcp (lib, `handshake`) | 23, 5 | none |

  The tests against real tools (CMake and GCC, debugpy, pytest, js-debug, lldb-dap,
  PostgreSQL, MariaDB, DuckDB's library, a real Python) skipped: none is in the Wine prefix.
  So did the Unix-only ones (`cfg(unix)`: links, shims as scripts, process groups).
- Found and fixed on the way: eight tests that expected Unix's joins (`/w/src` where Windows
  joins `/w\src`, a `file:///w` URI with no drive); a rooted `/abs/t.py` taken as the
  unittest module `.abs.t` (not absolute on Windows); a pack's seam call for a file not yet
  on disk matching no workspace (its path left as given while the roots were real, Windows'
  `\\?\C:\`, macOS' `/private/var` too); the Python and Node.js probes and the CMake
  launcher's steps started without `CREATE_NO_WINDOW` (a console window flashing up from the
  release build; not seen, the flag is what every other crate's spawns use).
- macOS: nothing compiled or ran for it in this pass; the type-check of 2026-12-13 predates
  C and C++'s rungs 2, 3 and 5, the Python pack, the databases' revisit and the packs, whose
  macOS items below were gone through on 2026-12-22.
- The app's own tests, `tools/windows/cross.sh test -p weep --bins`: 895 passed (py_debug's
  two among them, after their expected paths were joined as Windows joins them).

### 2026-12-24: the warnings, the script, the day's gpui-free crates

From Linux, `int/2026-12-24` at `28486327` and the lane `clippy-wine` on it (rustc 1.100,
MinGW-w64 13 and Wine from nixpkgs).

- The script: it failed at `aws-lc-sys` (`sched.h` not found; ureq 3.6 brings aws-lc-rs) until
  `CFLAGS_x86_64_pc_windows_gnu` named MinGW's pthreads headers; it sets that itself now, from
  the same `windows.pthreads` whose library it already linked. With no source tarball of the
  rustc in the store it ended without its message (`ls` failing under `pipefail`); now it
  fetches `rustc.src` when `<nixpkgs>`' rustc is the one in use and else names the command
  that fetches the tarball (the message was seen with a made-up version; the fetch itself was
  not run through the script, as this machine has the tarball).
- `tools/windows/cross.sh check --workspace --all-targets` and `… clippy --workspace
  --all-targets`, with nothing in the environment: both compile, the app included, and print
  no warning (before: 38 on the cross clippy, 35 on Linux's `cargo clippy --workspace
  --all-targets`, 39 places between them; Linux's prints none now either). Where the
  code stays as it was, an `allow` on the item says why: mostly long types and other matters
  of style, and two more. rustls 0.23.48 deprecates ring's `default_provider` (`weep-db`'s
  `tls.rs`; the other provider is aws-lc-rs', which ureq 3.6 links already; changing it is
  the owner's choice), and clippy's `missing_const_for_thread_local` asks windows-gnu for
  the `const` that is there (`focus_cycle.rs`, `list.rs`).
- `tools/windows/cross.sh test -p weep-http -p weep-helix -p weep-repl -p weep-toolchain
  -p weep-pyproject -p weep-terminal -p weep-lang -p weep-pack -p weep-settings -p weep-run
  --no-fail-fast -- --nocapture` (libraries, integration and doc tests; a skipped test counts
  as passed, and says so only with `--nocapture`), after the two fixes below:

| Crate | Passed | Failed, and why | Skipped inside (no such tool in the Wine prefix) |
|---|---|---|---|
| weep-http (lib, `server`) | 21, 9 | none (the 127.0.0.1 server's tests ran) | none |
| weep-helix (lib, `app`, `real_hx`, `table`) | 9, 12, 1, 1 | none | 1 (`hx`); the shell keys' three rows are `cfg(unix)` |
| weep-repl (lib; the history file's tests ran) | 47 | none | 11 (`python3`), 4 (F# Interactive: no .NET) |
| weep-toolchain (lib) | 106 | 1, Wine's: `rust::this_machines_toolchains` (no Rust in the prefix) | 8 (`jvm::`' quoted `JAVA_TOOL_OPTIONS` among them: no JDK; `jvm::`' other test ran) |
| weep-pyproject (lib, `installers`) | 58, 4 | none | 6, 4 |
| weep-terminal (lib; `status` ran) | 64 | 1, Wine's: `terminal::tests::echoes_through_a_shell` (it takes PowerShell, and Wine's `powershell.exe` is a stub that prints nothing; with the stub out of the way it takes `cmd` and passes) | the PTY tests are `cfg(unix)` |
| weep-lang (lib, `swap`) | 42, 1 | none | none |
| weep-pack (lib, `reload`) | 39, 1 | 1, Wine's: `install::tests::an_update_over_a_folder_in_use…` (Wine renames a folder with a file open in it, Windows does not; Windows' CI runs it) | none |
| weep-settings (lib) | 64 | none | none |
| weep-run (lib, a doc test) | 341, 1 | 2, Wine's: `testing::tests::a_build_that_fails…` and `…reports_as_text_without_a_helper` start `cargo` (none in the prefix) | 52 |

- Found and fixed, both the tests': `weep-run`'s `http::tests::a_row_resolves_to_the_launcher…`
  expected Unix's join (`/w/api/a.http` where Windows joins `/w\api/a.http`); `weep-helix`'s
  table ran its three shell rows through `sh`, `tr` and `grep`, now a `cfg(unix)` test of
  their own. Nothing found in the code.

### 2026-12-25: every crate's tests, the app's too

`int/2026-12-24` at `95d49102`: `tools/windows/cross.sh test --workspace --exclude weep --tests`
(2743 passed, 24 failed, a crate's shared modules counted once a test program) and
`tools/windows/cross.sh test -p weep` (1085 passed, 3 failed; 1088 and none after the fixes).

- Found and fixed, all the tests': an F# project's path without a drive
  (`weep-lsp`, `a_loaded_project_that_was_not_restored_is_said`), a path compared as text
  (`bookmarks.rs`) and a drive's letter in an address (`hierarchy_tool.rs`, two). They would
  have failed on Windows' CI too.
- Wine's, beside those in the tables above: `weep-cargo`'s tests that start `cargo`; two that ask
  PowerShell, a stub there (`weep-lsp`, `a_servers_whole_tree_ends_with_it`; `weep-mcp`,
  `the_server_listens_on_the_loopback_alone…`).
- **Not settled**: `weep-http`'s `a_server_that_never_answers_ends_at_the_time_limit_or_a_cancel`.
  A cancel is answered at once, but its thread waits on. Under Wine a socket shut down does not
  wake a thread reading from it (seen with two bare `TcpStream`s; on Linux it wakes in 5 ms).
  Whether Windows wakes it is for its CI to say. If not, the thread of a cancelled request stays
  until the request's time limit, and nothing else of it.

## On Windows 11 (2026-12-28)

`main` at `15909e2e`, the release build driven by `tools/fleet-probe/winprobe.py`, at 175 %.
What was seen of M13, Docker, Shell and the HTTP client stands in their sections below.

The workspace's tests (not the doc tests): 4026 passed, 27 failed. 18 were `weep-dap`'s lldb
tests without a Python on `PATH` (22 of 22 with one). The other nine, one by one:

- **WEEP's, fixed**: yaml-language-server 1.25.0 and later (`docs/yaml.md`, decisions 12 and
  16), two tests. They pass with 1.23.0, 1.25.0 and 2.0.0.
- **The tests', fixed**: `mklink` given a `/` (Svelte's rename); `csharp-ls.exe` taken for
  roslyn-ls by its name (two of C#'s); cargo-llvm-cov 0.9.4 no longer prints "Compiling"; gopls
  0.25.0 names `vet` in its watcher; clangd 23 names a type's further subtypes too. ShellCheck
  was looked for without `.exe`, so that part of `bash::` was always skipped.
- **csharp-ls's, accepted**: 0.30.0 restores a project by itself once a file of it is opened
  (`docs/csharp.md`, "The exception: csharp-ls"); the dead proxy keeps that off the network. The
  test no longer asks that nothing was restored. It also says that a start without its `server`
  subcommand will stop working; 0.24 refuses that word. WEEP now asks the program and starts it as
  its version wants (`Program::subcommand`).

The C# tests pass with roslyn-ls 5.8.0-1.26252.1, the install's pin, and with 5.13.0-1.26514.10.
5.13 does nothing when told of a created source, and names every `.json` of a project in place of
its `project.assets.json`: WEEP now tells it that the project changed too, and follows what a
restore writes (`docs/csharp.md`, "roslyn-ls 5.13"). Seen in the app: a file made and a
`dotnet restore` run outside WEEP, both taken up. The pin was not moved.

Also fixed: a WEEP started with Ctrl+C off, which Windows hands on to child processes, had
terminals in which Ctrl+C did nothing.

Two more, fixed and seen: the run icon's menu cut its hint line ("Shift+Click...") off at the
bottom; an open menu stayed on top of Goto (Ctrl+K) and of Run & Debug (Ctrl+R), which now take its
place.

## First, the tests CI leaves out

- **Windows**, with Node.js, js-debug (on `PATH`, or WEEP's install from the notification)
  and Chrome or Edge: `cargo test -p weep-dap --test js`. Expected: every test passes or says
  why it skipped. These are the first runs of js-debug over a named pipe (the review's B5).
  `cargo test -p weep-dap --lib server::` and `cargo test -p weep-toolchain job::` (CI runs
  them too) are the named pipe's and the Job Object's own tests.

  Seen 2026-12-22, on Windows 11 (x64, Rust 1.100 MSVC, Node 24, js-debug 1.117.0 installed
  by weep-dap's own `install` into a scratch `WEEP_TEST_ADAPTERS`, Edge as `WEEP_TEST_BROWSER`,
  Vitest, Jest, Mocha and TypeScript in a scratch `WEEP_TEST_NODE_MODULES`):
  - `--lib`: 119 passed. `--lib server::`: 11 passed. weep-toolchain `job::`: 4 passed.
  - `--test js`: 15 passed, none skipped. Four were the tests', fixed: the temporary folder
    canonical with `\\?\` (js-debug and LLDB answer such a path otherwise), `alive` through
    `kill -0` (no `kill` on Windows: `wait_gone` passed for nothing; now `tasklist`), npm's and
    tsc's `.cmd` shims not looked for, `node_modules` linked by a symbolic link only (now a
    junction). js-debug says a child session's breakpoint verified after the stop, not before:
    the test waits for it. `killing_the_client_process_kills_the_server_and_the_debuggees` now
    runs on Windows too (TerminateProcess, as Task Manager's End task): it passes.
  - `--test lldb` with LLVM 23.1.5's lldb-dap: 22 passed (`kill_ends_the_session_at_once` and
    `the_lldb_python_folder_stays_out_of_the_programs_path` now run on Windows). Why CI's
    sessions end at once: LLVM's Windows lldb loads `python3.dll` as LLDB starts and crashes
    without it (`could not load 'python3.dll'`, exception 0xC06D007E). With a Python on `PATH`,
    or the embeddable package in `lldb-python` beside the program, sessions run. The client now
    says so after lldb-dap's line. Whether the runner's image lacks a Python LLVM can load is not
    seen; CI's exclusion stays until a run there shows it.
  - Found in `--test lldb` and fixed: a pause stops as "exception" described "interrupt", not
    "signal SIGSTOP" (now "pause"); the Rust panic breakpoint bound past the prologue, inside an
    inlined `abort_internal` no panic reaches (now `-K false` on Windows). The tests' own: C built
    with `cc` and `unistd.h` (now LLVM's `clang`, a `unistd.h` of the test's), programs without
    `.exe`, the C runtime's frames named after files on no disk, the loader's worker threads and
    one `RtlUserThreadStart` root in the parallel stacks, the attach's stop on the thread Windows
    starts to break in (`DbgBreakPoint`).
  - LLDB's own on Windows, noted in the tests: a detach ends the attached program (0xC0000354,
    `process detach` in lldb itself too); a step in stops in Rust's drop glue whatever the
    step-avoid regex (`^.*$` too). Under load (20 sessions at once) one run's early `threads`
    was answered "Process is not running."; alone it passed four times.
  - The Rust rows, real cargo 1.100 and rust-analyzer: weep-toolchain 91 passed; weep-cargo 34
    and its five test files 15 passed (one test expected Unix's join, fixed); weep-lsp's
    rust-analyzer and clangd tests passed (its 8 failures are C#'s, Python's and the
    preview's); weep-run's libtest tests passed, the helper's three among them, with a program
    that calls `helper_main` first as WEEP's `main` does, named by `WEEP_TEST_HELPER` (they
    skip without it on Windows; their expected `src/lib.rs` now `src\lib.rs` there). The
    helper itself in the release build, a GUI program, is not run. weep-run's other 10 failures
    are the Go, .NET and JVM rows' tests.
  - Line ends: a clone with `core.autocrlf=true` (CRLF checkout) ran the workspace's tests but
    `weep` and `weep-dap`: three more failed than in the LF worktree, each over its data's
    `\r\n` (`weep-syntax` `blocks_comments_and_brackets_fold`, `weep-pack`
    `a_user_pack_may_replace_a_disabled_bundled_one`, `weep-run`
    `mstests_short_names_wait_for_its_file`). A `.gitattributes` now checks text out with LF
    everywhere; the MSTest console fixture, mixed on purpose, stays as it is. With it the
    same clone checks out LF and the three pass.
  - This machine's clang finds Visual Studio 2026 Community, which has no C++ tools, and links
    nothing outside a developer environment; the tests ran with Build Tools 2022's `LIB` and
    `INCLUDE`.
- **macOS**, with the same tools: `cargo test -p weep-dap --test js`.
  Seen 2026-12-22, on macOS 27.2 (Apple silicon), js-debug 1.140: it passes, Chrome started with
  `--use-mock-keychain` (with a scratch `HOME` it otherwise asks for a login keychain).

## Web

Windows:

1. Debug a `node` row with a breakpoint (Run & Debug). It stops there. While it is stopped,
   in PowerShell: `Get-ChildItem \\.\pipe\ | ? Name -like 'weep-dap-*'` lists one pipe,
   `weep-dap-<WEEP's process id>-<n>-<16 hex digits>`, and
   `Get-NetTCPConnection -State Listen -OwningProcess <id>` for the js-debug `node` WEEP
   started (Task Manager's Details, its command line ends in the pipe's name) lists nothing.
   Tests, 2026-12-22, on Windows 11: js-debug's sessions over the named pipe stop at
   breakpoints, in child sessions and forks (`tests/js.rs`, 15 passed); the pipe's own tests
   pass. The listings with WEEP running are still to do.
2. Stop the session: `Get-Process node` shows neither js-debug's nor the program's `node`.
   Tests, 2026-12-22, on Windows 11: `stopping_leaves_no_process_behind` passes (the server
   and both `node` processes gone, by `tasklist`).
3. Debug it again, and while it is stopped end WEEP from Task Manager (End task). Within a
   second `Get-Process node` shows neither, and the pipe is gone (B6: the Job Object).
   Tests, 2026-12-22, on Windows 11: the session's owner ended by TerminateProcess
   (`killing_the_client_process_kills_the_server_and_the_debuggees`) leaves neither the
   server nor the debuggees; `job::` passes. WEEP itself ended from Task Manager is still to do.
4. Debug a Vitest test from its run icon (the runner's fork is a child session, a second
   connection to the pipe). It stops in the test.
   Tests, 2026-12-22, on Windows 11: `a_vitest_test_stops_in_the_runners_fork` and
   `a_jest_test_stops` pass. The run icon is still to do.
5. Debug a `browser` row (Edge or Chrome). It stops in the page's script; Stop closes the
   browser; ending WEEP from Task Manager closes it too. If the browser does not start at
   all, note it: running inside the job is the new thing.
   Tests, 2026-12-22, on Windows 11: headless Edge starts inside the job and stops in the
   page's script (`a_page_stops_in_a_headless_browser`); after Stop no `msedge` with the test's
   profile was left (looked at by hand: the test checks it on Linux only). The window and the
   end from Task Manager are still to do.
6. Set `WEEP_DAP_TCP=1` before starting WEEP and debug the `node` row again: it stops, and
   `Get-NetTCPConnection` now lists js-debug's port on 127.0.0.1.
   Tests, 2026-12-22, on Windows 11: `server::tests::a_server_is_reached_over_tcp_too` passes.
7. Open the attach dialog (a `nodeAttach` row with no `pid`, or the attach action). The
   process list shows; no console window flashes up (`tasklist`).
   On Windows 11 (2026-12-22), below the GUI only: `tasklist /fo csv /nh` gives the quoted
   rows `parse_tasklist` reads (`"System","4","Services","0","14,748 K"`), and the listing's
   spawn sets `CREATE_NO_WINDOW` (`attach_popup.rs`, read). The dialog and the flash: not
   seen, still open.
   Tests, 2026-12-22, on Windows 11: an attach by the inspector's port passes; the attach by
   id is Unix's only in the tests. The dialog is still to do.
8. With `vscode-langservers-extracted` not installed and `npm` on `PATH`, open an `.html`
   file and click the notification's "Install into WEEP's folder". No console window
   appears; "Installed …" follows and the HTML server answers (completion after `<`).
   On Windows 11 (2026-12-22), below the GUI only: the new
   `web_markup::the_html_server_installed_into_weeps_folder_answers` runs
   `servers::install_command` as the app's `install.rs` runs it (`npm.cmd` by its full path,
   in WEEP's folder, standard input closed, `CREATE_NO_WINDOW`), offline from the test's npm
   cache. It passes: `servers::find` then gives the folder's `.bin\…-language-server.cmd`, the
   server answers `div` after `<`, and once the client is dropped no `node.exe` naming the
   folder is left. Fixed on the way: a server from a `.bin` is cmd.exe running `node.exe`,
   and the client killed cmd.exe only; on Windows it now starts the server in a Job Object
   (`client.rs`). Not changed: the app's install has no time limit and no job. The
   notification, the click and the window: not seen, still open.
9. A project with Prettier in `node_modules` and `editor.formatOnSave` on: save a badly
   indented `.ts` file. It is reformatted; no console window flashes; afterwards
   `Get-Process node` shows no `node` left by Prettier.
   On Windows 11 (2026-12-22), below the GUI only, Node.js 24.14.1 from
   `C:\Program Files\nodejs`: weep-format's tests against the real Prettier 3.10.3 and
   Stylelint 17.16.0 run and pass. Prettier started through `prettier.cmd` on `PATH`: after a
   format no `node.exe` naming the project is left; a format past its time limit ends as
   timed out and its `node.exe` is gone within 5 s (the Job Object). A `.prettierrc` with
   `endOfLine: crlf` answers CRLF, read back to the buffer's LF. Fixed on the way: the
   formatter's package was not found from a `.bin` shim or npm's global folder (`real.rs`,
   so these tests had all skipped); a `\\?\` script path or folder handed to node (Node.js 24
   fails, `EISDIR lstat 'C:'`) is now written plain (`weep_toolchain::drive_path`, `run.rs`).
   ESLint as a formatter: not run. The save and the window: not seen, still open.
10. The closing pass' Fleet-skin list (`docs/web.md`, "The closing pass", "Seen") in one
    go: the npm tool and a script run from it, `package.json`'s hints, HTML and CSS
    completion and rename, the Tests tool with Jest, Coverage on a Vitest project, the
    Toolchains selector with an `.nvmrc` (nvm-windows' versions listed).
    On Windows 11 (2026-12-22), below the GUI only, the tools from a scratch `node_modules`
    (`WEEP_TEST_NODE_MODULES`, a directory junction for each test's link: Developer Mode is
    off, so no symbolic links): weep-npm's tests pass, Coverage with the real Vitest 5.1.2
    and c8 among them; weep-run's `testing::web` passes against the real Vitest, Jest 30.5.2,
    Mocha 12.0.3 and node:test, and `node::` with the real node, npm and pnpm (yarn and bun
    not installed). weep-lsp's `web::` (vtsls 0.3.0, TypeScript 6.0.3), `web_markup::`
    (`vscode-langservers-extracted` 4.10.0) and `frameworks` (Svelte, Astro, Tailwind CSS,
    Vue) run; see the failures below. The Toolchains: a new test finds nvm-windows'
    versions under the `root:` of its `settings.txt`, fnm's under `%APPDATA%\fnm` and Volta's
    under `%LOCALAPPDATA%\Volta`, none with a `bin`; Volta's `node.exe` beside
    `volta-shim.exe` is a shim, `C:\Program Files\nodejs`'s is not. An `.nvmrc` with CRLF is
    read. Fixed on the way: those three defaults (only `NVM_HOME` itself and `~/.volta` were
    looked in); the servers' `file:///c%3A/…` URIs, which matched none of WEEP's
    `file:///c:/…` (no diagnostics found for an open file, a class listed as its own
    implementation): `file_uri::repair_json` now writes a drive in WEEP's form on Windows; a
    framework's TypeScript or plugin folder handed over with `\\?\`, as a test's
    canonicalized root gave it (Vue's server fails to start, `EISDIR lstat 'C:'`):
    `servers.rs` now writes those folders plain whichever way they come. Failing, not fixed: in the HTML server a
    script's completion lacks the TypeScript library (`toFixed`): its npm package looks for
    TypeScript at `node_modules\node_modules\typescript`, the package's layout and not
    Windows'. Vue: `the_vue_server_asks_the_type_server_through_the_client` (no relayed
    request in the first 20 s) and `directives_are_the_vue_servers_and_both_servers_say_whats_wrong`
    (vtsls publishes nothing for `App.vue`) fail with `@vue/language-server` 3.4.4; the
    relay itself works (the other Vue tests pass); not traced. The Fleet-skin list itself:
    not seen, still open.

macOS:

1. Debug a `node` row. It stops; while stopped `ls -ld "$TMPDIR"/weep-dap-* /tmp/weep-dap-*`
   shows one folder, `drwx------` (under `$TMPDIR`, or `/tmp` where that path is too long for
   a socket); after Stop the folder is gone.
2. Debug it again and `kill -9` WEEP while it is stopped. Within a second `pgrep -fl node`
   shows neither js-debug nor the program (the watchdog).
3. Items 4, 5, 8, 9 and 10 above (`pgrep -fl node` for `Get-Process node`; no console window
   to watch for).

Seen 2026-12-22, on macOS 27.2 (Apple silicon, Rust 1.100), in the app: 1 as written; 2, no `node`
left within a second (the empty socket folder stayed; the watchdog now removes it, tested below
the GUI); of 3, a Vitest test stopped in its fork (Vitest's own 5 s limit then fails a test held
longer), Chrome debugged and only its own window closed by Stop, a missing server said once,
Prettier on save. Fixed (every system): the first component of a workspace whose vtsls already ran
got no answers from it; vtsls is now started again with Vue's plugin.

## Databases, with the keyrings

Windows (Credential Manager, Windows Credentials):

1. A PostgreSQL connection with `"savePassword": "forever"`: connect. The password prompt
   has "Save in the system's keyring" ticked; after the connect an entry named
   `weep://connection/<the connection's key>` is there. Note its user name and label (on
   Linux gpui labels it `zed-github-account`).
2. Restart WEEP and connect: no prompt.
3. Change the user's password on the server (`ALTER USER … PASSWORD …`) and connect: the
   prompt comes with the server's words; after the new password is taken the entry holds it
   (restart, connect, no prompt).
4. Set `savePassword` to anything else, then remove the connection from the file: the entry
   is gone after each (start again from 1 for the second).
5. An SQLite file connection: no prompt, no entry.
6. The Database tool, the grid, an edit submitted, a CSV file as a table, completion in a
   `.sql` file: as on Linux (`docs/databases.md`, "What was seen").

2026-12-22, on Windows 11: items 1 to 6 not looked at; they need the GUI and the Credential
Manager. Underneath, `cargo test -p weep-db` passes whole: lib 275, `ddl` 3, `drivers` 33,
`edit` 3, `files` 6, `hints` 4, `mysql` 1, `postgres` 1, `secure` 5 (and 1 ignored, a helper
of the tunnel test). `postgres` and `edit` ran on a scratch PostgreSQL 17.7 (EDB's zip),
`mysql` on a scratch MariaDB 11.4.9 (its zip), both on 127.0.0.1; with
`WEEP_TEST_DUCKDB_INSTALL=1` every DuckDB test ran. The tests' own Unix assumptions were
mended: `on_path` without `.exe`, the servers' sockets (WEEP's client has none on Windows;
the setup connects over TCP), Windows' `mariadb-install-db.exe` (another program with other
options), a lib test that expected Unix's `/w/certs/ca.pem` join. The keyring itself is
gpui's, not in weep-db: nothing of it ran.

macOS (Keychain Access, the login keychain): items 1 to 6. Also note whether macOS asks to
let WEEP use the keychain item after a rebuild (an unsigned build is a new program to it).

Seen 2026-12-22, on macOS 27.2 (Apple silicon, Rust 1.100), in the app: 1 to 5 as written (an
internet password, server `weep://connection/<key>`). After a rebuild macOS does ask, an ad-hoc
signature being a new program to it, and WEEP says "connecting" until the answer. 6: the tree, the
grid, a cell edited and submitted, completion, a CSV file as text and as a table. Fixed: a double
click opened the cell's editor and left the focus on the grid, so typing missed it (every system).

## C and C++

Windows (LLVM's installer: clangd and lldb-dap on `PATH`):

1. A folder with `compile_commands.json`, a `.c` and a `.cpp` file: errors underlined,
   completion, go to declaration in both; one `clangd.exe` for the folder.
   On Windows 11, 2026-12-22, below the GUI: `cargo test -p weep-lsp live::clangd` with
   LLVM 23.1.5's clangd on `PATH` passed (one clangd for `a.c` and `b.cpp`: the unknown
   field's error, completion, go to definition, the header's path compared as real paths).
   The underlines and the one `clangd.exe` need the GUI: open.
   Seen too: this machine's clang finds no MSVC headers by itself (`'cstdio' file not
   found`, with a database from Ninja and without one), as the newest Visual Studio here
   (Community 2026) has no C++ tools and Build Tools 2022 has them. Inside Build Tools'
   developer prompt (`INCLUDE` set) the same file checks with no error
   (`clangd --check`). So clangd's standard headers on Windows depend on how WEEP was
   started.
2. `"lsp.clangd.arguments": ["--compile-commands-dir=<a build folder>"]` in the user's
   settings, the database moved there: clangd finds it (the errors stay right).
   On Windows 11, 2026-12-22, below the GUI: the live test's `lsp.clangd.arguments`
   (`-j=1`) reach clangd's command line; `clangd --check --compile-commands-dir=bninja`
   says "Loaded compilation database from ...\bninja\compile_commands.json" and takes its
   `-I`. The errors in the editor need the GUI: open.
3. A file `x.C` opens as C (C's colours, clangd's C diagnostics).
   On Windows 11, 2026-12-22: half of it holds. WEEP reads `x.C` as C (`weep-lang`'s tests,
   extensions without regard to case). clangd reads it as C++ whatever the `languageId`:
   opened over LSP with `"c"` and with `"cpp"`, `int class = 1;` gave the same C++ errors
   both times (clang's driver takes `.C` as C++, on every platform). Not fixed: whether
   `.C` is C++ in WEEP, as clang, GCC and CMake have it, is the owner's decision. The
   colours need the GUI: open.
4. Build a program with `clang -g -o hello.exe hello.c`, a `command` row naming
   `hello.exe`: Debug it from Run & Debug. It stops at a breakpoint with its variables.
   Tests, 2026-12-22, on Windows 11: a C program built with LLVM 23.1.5's `clang -g -O0`,
   launched through weep-dap's client, stops at its breakpoint with `x = 41` (`int`), steps,
   evaluates and exits with its code (`c_breakpoint_frames_variables_step_and_exit`). lldb-dap
   needs a Python it can load (`python3.dll`): without one it crashes as LLDB starts, and WEEP
   now says what to do after its line. The row and the window are still to do.
5. If an `lldb-python` folder sits beside `lldb-dap.exe` (LLVM builds that link one Python):
   the debugged program prints its `PATH` without that folder (commit `77d3142`).
   The code looks beside WEEP's own executable, not beside `lldb-dap.exe` (README, "lldb-python").
   Tests, 2026-12-22, on Windows 11: Python 3.14.2's embeddable package unpacked as
   `lldb-python` beside the test's executable, no Python on `PATH`: every lldb test passes, and
   the launched program's `PATH` is the test's own, without the folder
   (`the_lldb_python_folder_stays_out_of_the_programs_path`).

CMake (rungs 2, 3 and 5; Visual Studio's Build Tools and Kitware's CMake, first outside a
developer prompt, then inside one with Ninja on `PATH`):

6. A CMake project with an executable and a GoogleTest target: the build tool's tool lists
   the targets; Run on the executable builds it and runs it in a run tab. **No console window
   appears** for `cmake`, the build or the program (the launcher, WEEP's own GUI program,
   starts them with `CREATE_NO_WINDOW` since 2026-12-20). Note the generator WEEP picked
   (Visual Studio's outside the prompt, Ninja inside) and the build folder.
   On Windows 11, 2026-12-22, below the GUI, with Kitware's CMake 4.4.4 and Build Tools
   2022 (MSVC 19.44): `cargo test -p weep-cmake` passed, lib 29, `tests/real.rs` 3, once
   outside a developer prompt and once inside Build Tools' (`VsDevCmd.bat -arch=x64`, its
   own Ninja on `PATH`). `tests/real.rs` skipped before: it looked for `cc`, `gcc` or
   `clang` on `PATH`, and outside a prompt there is none; it now also takes a Visual
   Studio with C++ tools (`vswhere`). The launcher by hand: outside the prompt
   `cmake -S <p> -B <p>\build -DCMAKE_EXPORT_COMPILE_COMMANDS=ON`, CMake chose
   "Visual Studio 17 2022" (Build Tools; Community 2026 has no C++ tools), the folder
   `build`, the program `build\Debug\hello.exe`; inside the prompt `-G Ninja
   -DCMAKE_BUILD_TYPE=Debug`, the program `build\hello.exe`. Both spawns of the launcher
   (each step and the program) set `CREATE_NO_WINDOW`; the program had a console host of
   its own as a child, which a process started without a window gets. The tool's tree,
   the run tab and the absence of windows need the GUI: open.
   Seen too: the launcher prints the executable with mixed separators
   (`C:/.../build\Debug/hello.exe`), the reply's folder joined with its artifact; it runs.
7. **Likely wrong, look first:** outside a developer prompt WEEP's own folder is configured
   with Visual Studio's generator, and CMake ignores `CMAKE_EXPORT_COMPILE_COMMANDS` for it
   (only the Makefile and Ninja generators write `compile_commands.json`). Expected from the
   code: clangd finds no database for the project, so its errors are wrong (no include
   paths). If so, note it; the fix is a decision (Ninja through a developer environment, or
   clangd told of nothing).
   On Windows 11, 2026-12-22: so it is. CMake 4.4.4 with "Visual Studio 17 2022" and
   `-DCMAKE_EXPORT_COMPILE_COMMANDS=ON` writes no `compile_commands.json`; Ninja inside the
   prompt does. Without a database `clangd --check` takes its fallback (`clang <file>`):
   the project's own `-I` is missing (`use of undeclared identifier 'add'`, inside the
   prompt), and on this machine the standard headers too (item 1). Not fixed; the options
   are the owner's: (a) leave it and say so in `docs/c-cpp.md`; (b) the launcher loads
   Build Tools' environment (`vswhere`, `VsDevCmd.bat` or `vcvarsall.bat`) for the
   configure and every build, and takes Visual Studio's own Ninja: a batch file run and
   its variables read for each step, an instance and architecture to choose, no `.sln`
   for the user; (c) WEEP writes `build\compile_commands.json` itself from the file API's
   reply it already reads (each target's `compileGroups`: fragments, includes, defines;
   the compiler from the cache): a writer and its tests, the Debug configuration's flags
   only, nothing for the standard headers where clang finds no MSVC; (d) a second
   folder configured with Ninja for clangd alone: (b)'s environment, and a configure
   twice.
8. A compile error in the build: the Problems tool has it at its file and line, from MSVC's
   `file(line,col): error C…` line (and from clang-cl's if that is the compiler).
   On Windows 11, 2026-12-22, below the GUI: MSVC through MSBuild printed
   `C:\...\bad.c(2,10): error C2065: 'missing': undeclared identifier [C:\...\bad.vcxproj]`,
   through Ninja `C:\...\bad.c(2): error C2065: ...`, clang-cl through Ninja
   `C:\...\bad.c(2,10): error: use of undeclared identifier 'missing'`. `tests/real.rs`
   read MSVC's at `bad.c` line 2, with both generators; the three lines are now a unit
   test (`messages::tests::the_lines_msvc_and_clang_cl_printed_on_windows`). The Problems
   tool needs the GUI: open.
9. Stop a long-running target from its run tab: the program is gone (`Get-Process`), the
   launcher too.
   On Windows 11, 2026-12-22, below the GUI: the launcher running a target that sleeps,
   stopped as `Run::kill` stops a run (`taskkill /PID <launcher> /T /F`): the target, its
   console host and the launcher ended; `Get-Process` found none a second later. Seen
   too: an MSBuild node (`/nodemode:1 /nodeReuse:true`) from a build under Visual Studio's
   generator stays after the build, as MSBuild means it to, and ends by itself when idle;
   `MSBUILDDISABLENODEREUSE=1` on the launcher's build would keep it from staying (not
   done). From the run tab needs the GUI: open.
10. The GoogleTest target from its `TEST` run icon: the Tests tool's tree, a failed
    assertion's place and values; Catch2 the same; a `weep.ctest` row runs CTest with its
    tests in the tree. In a multi-configuration folder the executable is under `Debug\`.
    On Windows 11, 2026-12-22, below the GUI: `cargo test -p weep-run --lib -- cmake
    testing::cc` passed, 32, outside a prompt (Visual Studio's generator, a
    multi-configuration folder) and inside one (Ninja), against GoogleTest 1.15.2 and
    Catch2 3.7.1 built into a scratch prefix (`CMAKE_PREFIX_PATH`) and CTest 4.4.4. Found
    and fixed: in a multi-configuration folder the CTest listing and the debugging of one
    CTest test named no configuration, and CTest then lists no test (the run passes
    `-C Debug`, the listing gave none); they now take the launcher's `Debug` there, a
    single-configuration folder is listed as before. Two of the test's own Unix habits
    fixed with it: its stand-in for the launcher ran `ctest` without `-C`, and it expected
    the test's program at `build/gt` (it is `build\Debug\gt.exe`). The tree, the failed
    assertion's place and the `weep.ctest` row need the GUI: open.
11. Debug the executable from `main`'s run icon (lldb-dap from LLVM's installer, item 4):
    it is built, then stops at a breakpoint. MSVC's PDB with lldb is LLVM's to read: note
    what shows.
    On Windows 11, 2026-12-22, below the GUI: the launcher's debugger build (`artifact`)
    named an executable that is a file, in `tests/real.rs`, with both generators. The
    debugging is the debugger lane's: open.
12. Switch Header/Source (`weep/switch-source-header`) on a `.cpp` with its `.h`.
    On Windows 11, 2026-12-22, below the GUI: in `live::clangd` clangd's
    `textDocument/switchSourceHeader` answered `shape.h` for `shape.cpp` and back, and
    `null` for a `.cpp` with no header, the paths read from its `file:///C:/` URIs. The
    action needs the GUI: open.

macOS (Xcode's command line tools):

1. Items 1 to 3, with Xcode's `clangd` (`xcrun --find clangd`, put on `PATH`).
2. Item 4 with `clang -g -o hello hello.c`: lldb-dap is found through `xcrun` without being
   on `PATH`.
3. Items 6, 8 to 12 with Homebrew's or Kitware's CMake (Unix Makefiles or Ninja; no
   multi-configuration folder unless Xcode's generator is asked for).

Seen 2026-12-22, on macOS 27.2 (Apple silicon, Rust 1.100), CMake 4.1, Make and Ninja: clangd's
problems, completion and hints; lldb-dap through `xcrun` (its first start took over 5 s); a target
run, stopped and debugged, GoogleTest's rows, a compile error in Problems. Not seen in the app:
Catch2, CTest rows, `x.C`, `lsp.clangd.arguments`. A file open before the first configure keeps
clangd's "file not found" until it is edited. Fixed: a run's `PWD` named WEEP's folder, not the
run's.

## Python

Windows (python.org's installer, then a project with a `.venv` made by `python -m venv` and
one by `uv venv`, `pytest` and `debugpy` in them; basedpyright and Ruff):

1. Open the project: the interpreter's status item names the `.venv`, whose interpreter is
   `.venv\Scripts\python.exe`; "Toolchains" lists it and python.org's install
   (`%LOCALAPPDATA%\Programs\Python\Python3xx`). **No console window** flashes while the
   interpreters are probed (`CREATE_NO_WINDOW` since 2026-12-20). The Microsoft Store's
   `WindowsApps\python.exe` stub, if on `PATH`, is not listed and the Store does not open.

   Seen 2026-12-22, on Windows 11, at library level (`python::discover` and `probe` on a
   scratch project): a `python -m venv` `.venv` and a `uv venv` `.venv` are detected, reason
   `.venv`, `Scripts` on `PATH`, versions probed. python.org's 3.14 install was not found
   before: fixed (`Env::installs`, `%LOCALAPPDATA%\Programs\Python`, `%ProgramFiles%`,
   `%ProgramFiles(x86)%`, `%LOCALAPPDATA%\Python`). The Store stub is on this `PATH` and not
   listed; it was what weep-repl's tests and debugpy's `PATH` fallback ran (exit 9009): fixed,
   `is_shim` passes it over. Open: the status item, "Toolchains", and no window flashing.
2. uv's managed interpreters (`uv python install 3.12`) and pyenv-win's
   (`%USERPROFILE%\.pyenv\pyenv-win\versions`) are listed. The code looks for uv's in
   `%APPDATA%\uv\data\python` unless `UV_PYTHON_INSTALL_DIR` is set: compare with what
   `uv python dir` prints.

   Seen 2026-12-22, on Windows 11 (uv 0.10.11): `uv python dir` prints
   `%APPDATA%\uv\python`, not `uv\data\python`. Fixed: `%APPDATA%\uv\python`, and
   `uv\data\python` only where `uv\data` exists (uv's old layout). A uv 3.13 is listed as
   `uv 3.13.12`, its minor-version junction not twice. pyenv-win's 3.14.2 is listed; its
   `shims` folder on `PATH` holds `python.bat` and extensionless shell scripts, and
   `find_on` returned the shell script: fixed (on Windows `.exe`, `.cmd`, or a name that has
   its extension), and `walk_path` takes `python.bat` as pyenv's shim, never run. Open: the
   "Toolchains" list in the app.
3. basedpyright's and Ruff's diagnostics show; with neither installed the notification's
   install (`uv pip install --target`) puts Ruff where WEEP then finds it (`Scripts` or
   `bin` under WEEP's `servers\ruff`: note which).

   Seen 2026-12-22, on Windows 11: `uv pip install --target <folder> ruff` (uv 0.10.11)
   puts `ruff.exe` in `bin`, not `Scripts`. `package_bin` now looks in `bin` first, then
   `Scripts`. weep-lsp's `python` tests pass with basedpyright 1.x and Ruff 0.17.8 from uv's
   tools: the chosen environment, settings, extra paths, lints, fixes, formatting. Two were
   the tests' own: Pyright writes `file:///c%3A/...`, so they compare by path now, and
   `/abs/x` is not absolute on Windows. Open: the diagnostics and the install notification in
   the app.
4. A `python` row and the main guard's icon run the file in a run tab; `python.extraPaths`
   reaches the program (`PYTHONPATH` joined with `;`).

   Seen 2026-12-22, on Windows 11: `add_python_path` joins with `;` (`std::env::join_paths`;
   its test passes). Open: the run tab and the main guard's icon.
5. A test from its icon: the Tests tool's tree, a failure's assertion and place (pytest's
   node ids keep `/` on Windows); unittest the same.

   Seen 2026-12-22, on Windows 11 (pytest 9.2.0): weep-run's pytest and unittest tests run
   the real tools and pass; node ids keep `/` (`tests/test_math.py::...`). A suite was named
   by its whole path when the root was spelled `\\?\C:\...` and the file `C:\...`: fixed,
   `protocol.rs`' `suite_name` strips the prefix and compares the parts without case on
   Windows. Open: the Tests tool's tree and a failure's place in the app.
6. Debug a test and a `python` row: debugpy stops at the breakpoint, the frames open the
   files (debugpy may spell a drive or folder in another case than WEEP: if a frame does not
   open its file, or counts as a library frame, that is it). A `subprocess` child's session
   connects over 127.0.0.1 (note whether the firewall asks). Stop leaves no `python.exe`
   (`Get-Process python`).

   Seen 2026-12-22, on Windows 11 (debugpy 1.8.23): weep-dap's `python` tests pass, the
   attach by process id among them (debugpy injects without gdb on Windows; before, the
   test skipped for want of gdb, and its "is it alive" check used `kill -0`, so it held on
   Windows without looking). A breakpoint set on a `\\?\C:\...` path never stops: the
   tests' own spelling, fixed; WEEP's workspace paths have no `\\?\`. A `subprocess` child's
   session stops at its breakpoint. With the workspace spelled `c:\users\...`, breakpoints
   stop, in a child too, but the frames are in the disk's case (`C:\Users\...`): the app's
   `respell` now maps a frame through its canonical path, so such a frame is the workspace's
   and not a library's (type-checked, `cargo check -p weep`, not seen). No `python.exe` is
   left after the tests (`Get-Process python`). Open: the frames opening their files, and the
   firewall.
7. A conda environment (Miniconda): found, its `Library\bin` on `PATH` for runs.

   Not checked 2026-12-22: no conda on this machine.

macOS (Homebrew's Python and python.org's, a `.venv`): items 1 to 6 (`bin/python3`; pyenv's
shims on `PATH` are passed over and never run). Not looked at either.

Seen 2026-12-22, on macOS 27.2 (Apple silicon, Rust 1.100), Python 3.13 and a `.venv`, in the app:
the status item and the selector, basedpyright's and Ruff's problems, a pytest failure in the
Tests tool, a test debugged with debugpy. Homebrew's and python.org's Pythons are now found with
neither on `PATH` (an app opened from the Finder; tested on made-up folders, neither being
installed). Fixed (every system): with a child process under debugpy its output came twice and its
end could take the whole session with it. debugpy's own attach by process id times out here. Not
checked: pyenv, conda.

The pack's last passes (2026-12-22: the project's tools, the console, environments and paths),
on Windows:

8. Poetry's, PDM's and Hatch's projects (a `pyproject.toml` with `[tool.poetry]`, one with
   `[tool.pdm]` and a `pdm.lock`, one with `[tool.hatch.envs]`): the Python tool's tree, "Install
   poetry install" (`pdm install`, `hatch env create`) run from its row, the tree read again when
   it ends; `poetry.executable` set to a `poetry.exe` not on `PATH` is the program the row runs
   (the run tab's command line).

   Seen 2026-12-22, on Windows 11 (Poetry, PDM and Hatch from `uv tool install`): weep-pyproject's
   `tests/installers.rs` runs the rows' lines and passes, after two fixes of the test's own:
   the tools were looked for without `.exe`, so the tests skipped, and the scripts' single
   quotes (`python -c 'print(42)'`) are not quotes to Windows. The coverage test with a bare
   venv skipped (it asked for `python3`) and read `lib/python3.x`; it runs and passes now.
   Open: the tree, the run tab, `poetry.executable`.
9. Poetry's environment (`%LOCALAPPDATA%\pypoetry\Cache\virtualenvs`) and pipenv's
   (`%USERPROFILE%\.virtualenvs`) found and tagged in "Toolchains"; a new terminal (PowerShell
   and `cmd`) has `VIRTUAL_ENV` and the environment's `Scripts` first on `PATH`.

   Seen 2026-12-22, on Windows 11: Poetry reports `%LOCALAPPDATA%\pypoetry\Cache\virtualenvs`.
   weep-toolchain's test with real Poetry, pipenv and Hatch passes. Poetry's environment was
   not found before: Poetry hashes the folder as `os.path.normcase` spells it (lower case, no
   `\\?\`), WEEP hashed `\\?\C:\...`. Fixed: on Windows `managers.rs` also tries the plain and
   the lower case spellings. `terminal_env` puts the environment's folders first, joined with
   `;`, and its tests pass. Open: a real terminal, PowerShell and `cmd`.
10. The environment deleted while WEEP runs, then a run, a debug start and a new console: each
    finds the interpreter again, the warning's card shows both paths whole.

    Not checked 2026-12-22: needs the app.
11. The console (New Python REPL Tool): an entry, `input()`, a traceback, Ctrl+C on
    `while True: pass` (Windows has no process group signal: note what ends it, and whether
    `python.exe` is left in `Get-Process python`), `exit(3)` and Enter for a new process.

    Seen 2026-12-22, on Windows 11, at library level (weep-repl's tests, real Python 3.14):
    Ctrl+C did nothing on Windows; now the console's helper sends `CTRL_C_EVENT` to its own
    hidden console, which interrupts `while True: pass`, `time.sleep` and a child it waits
    for (`_thread.interrupt_main` stops only the first). `subprocess.run` hung (the helper's
    pending read on stdin blocks a child's start): the helper keeps stdin for itself and gives
    children `NUL`. `exit(3)` crashed the helper (0xC0000005): stdin is read unbuffered now.
    The session runs in a Job Object: killing it ends what the code started, no
    `python.exe` left. F# Interactive's Ctrl+C is still an error on Windows. Open: the
    console in the app.
12. "No debug adapter found", then its link: debugpy put into WEEP's `adapters\debugpy`
    (uv's `--target`, or `python.exe -m pip install --target`) and the session starting
    from it; a `weep.python-attach` row with `pathMappings` to a debuggee listening on
    127.0.0.1 (note whether the firewall asks).

    Seen 2026-12-22, on Windows 11: the install line is `uv pip install --no-python-downloads
    --python <interpreter> --target <folder> debugpy`; debugpy is a package there, no program,
    so `bin` or `Scripts` does not matter. weep-dap's install test
    (`WEEP_TEST_DEBUGPY_INSTALL=1`, python.org's 3.14 without debugpy) installs it with uv
    and debugs from it. Every Python spawn looked at sets
    `CREATE_NO_WINDOW` (the probe, the managers' questions, the adapter and its install,
    coverage, the servers, runs, the console). Open: the notification, its link, the
    firewall.
13. `pyproject.toml`: run icons on the scripts; a requirement with
    `; sys_platform == "win32"` gets no "not for" hint there, one with `sys_platform == "linux"`
    does.

    Seen 2026-12-22, on Windows 11: `spec`'s marker tests pass; `sys_platform` is `win32`,
    `platform_system` `Windows`, `os_name` `nt`. Open: the hints in the editor.

macOS: items 8 to 13, with Poetry's `~/Library/Caches/pypoetry/virtualenvs`, the console's
Ctrl+C (a process group's SIGINT, as Linux), and `sys_platform == "darwin"` for 13.

Seen 2026-12-22, on macOS 27.2 (Apple silicon, Rust 1.100): the console and its Ctrl+C in the app;
the rest by the library tests only.

14. The console's history and completion (2026-12-24, `docs/python.md`). Run two entries, quit
    WEEP, start it, open a console: Up brings them back. The file is
    `%APPDATA%\weep\console-history\python\<folder>-<hash>.txt` on Windows (the root `C:\Users\me\proj`
    gives `proj-` and 16 hexadecimal digits: check the name is valid), `~/Library/Application Support/weep/...`
    or wherever WEEP's config folder is on macOS. On Unix its mode is 0600; on Windows it has
    the folder's ACL (nothing set: note whether `%APPDATA%` is the user's alone, as it is by
    default). `"weep.console.keepHistory": false` in settings.json: no file grows. Then Tab
    after `os.pa` (after `import os`): the list over the field, a name taken with Enter; on
    Windows the driver's answer comes through the same pipes (CRLF must not reach the names:
    look for a stray box or `\r` at a row's end). F# Interactive: Tab indents, the history file
    under `console-history\fsharp`. A Hatch project with a `[[tool.hatch.envs.test.matrix]]`:
    the Python tool lists `test.py3.12-…` rows, by `hatch env show`'s names.

    Not looked at on either system.

## Packs and the pack index

Windows:

1. Install a pack from a folder and from a `.zip` (the Plugins tab, `weep/install-pack`);
   enable it; then install it again over itself (an update in place renames the old folder
   aside: if a file in it is held open, Windows refuses the rename; note the words).
   2026-12-22, on Windows 11, at library level (the Plugins tab not looked at):
   `cargo test -p weep-pack` passes, lib 40, `reload` 1; its tests install from a folder and
   from a `.zip`. A file of the installed folder held open, however it is shared (Rust's own
   `File::open` shares deletion), makes the move fail with "Access is denied" (os error 5).
   The words were that bare error after the folder's name; they are now "<folder> is in use:
   a file in it is open in another program, or a program from it runs. Close it, then install
   again; the installed version is unchanged (Windows: ...)" (`install.rs`, with a test),
   and the old version stays whole. A zip whose names escape Windows' way (`..\x`,
   `sub\..\..\x`, `C:\x`, `C:x`, `\\server\share\x`, `\x`) was already refused whole; a
   part of dots and spaces alone (`...`, `.. `), which Windows reads as `..` or the folder
   itself, is now refused too.
2. The sample pack (`examples/pack`): its action, its tool, status item, code vision, Goto
   group and settings page show; its `tap` test runner runs. A pack's process starts with no
   console window and dies with its time limit or a stop (`taskkill /T`).
   2026-12-22, on Windows 11, at library level (the sample pack's surfaces need the GUI):
   `cargo test -p weep-plugin` passes, lib 8, `host` 26, `seams` 5, with Git's `usr\bin`
   on `PATH` for `echo`, `sh` and `sleep`. A stop or a time limit ran `taskkill /T` alone,
   which misses a child whose parent has ended: a pack's process now runs in a Job Object
   with `CREATE_NO_WINDOW` (`process.rs`), and the group tests, now run on Windows too,
   find the `sh`'s `sleep.exe` gone after a stop, a drop and a time limit. Starting a process
   in a Job took some 0.5 to 0.8 s with five at once, past a call's budget: the job's resume
   read a snapshot of every thread of the system; it now resumes the main thread by its
   handle (`weep-toolchain`'s `job.rs`), some 20 ms. No window was looked at.
3. With `weep.packs.index.enable` on: the "Available" half lists the index; Install
   downloads, checks and unpacks; the kept copy is `weep\pack-index` under
   `%LOCALAPPDATA%`.
   2026-12-22, on Windows 11: `cargo test -p weep-pack-index` passes, lib 6, `server` 5
   (a local server: the index read, kept, read again from the copy). The folder is
   `pack_host::cache_dir`'s parent (`%LOCALAPPDATA%\weep`) joined with `pack-index`, read
   in the code; the app was not run, so the file there was not seen.
4. `weep --check-pack <folder>` from PowerShell prints its words to the console (the release
   build attaches to its parent's console).

macOS: items 1 to 4 (`--check-pack` from Terminal).

Seen 2026-12-22, on macOS 27.2 (Apple silicon, Rust 1.100), in the app: 1 to 4, from a folder, a
zip and the index on weep.cc, the sample pack's settings page too. Its `tap` runner is on no
language's row, so the app has nothing to start it with.

## The databases' revisit and the MCP server

Windows (and macOS): the revisit's surfaces (`docs/databases.md`, "What was seen": the
connection form, the history popup, DDL and reveal, the hints, DataGrip's `dataSources.xml`)
as on Linux; with `weep.database.mcp.enabled` the server listens on 127.0.0.1 only
(`Get-NetTCPConnection -State Listen -OwningProcess <WEEP>`), no firewall prompt, and an agent
with the written `.mcp.json` lists the connections. DuckDB's library installed on the click
loads (it may need Microsoft's C++ runtime, `docs/databases.md`).

2026-12-22, on Windows 11, at library level (the surfaces and the firewall prompt need the
GUI): `cargo test -p weep-mcp` passes, lib 23, `handshake` 10. A new Windows test starts the
server, finds it in `Get-NetTCPConnection -State Listen` on 127.0.0.1 alone, writes
`.mcp.json` with `config::with_entry`, and a Node.js 24 client reads that file, fills
`WEEP_MCP_URL` and `WEEP_MCP_TOKEN` from the variables a terminal gets, shakes hands, lists
the tools and calls `list_connections`. DuckDB 2.0.1's `duckdb.dll`, installed through
`library::install` and loaded: it imports only `KERNEL32`, `WS2_32` and `RstrtMgr`
(`dumpbin /dependents`), so it needs no C++ runtime.

Seen 2026-12-22, on macOS 27.2 (Apple silicon, Rust 1.100): the server listens on 127.0.0.1 alone,
401 without the token, a client in WEEP's terminal lists the connections, an agent's question
shows as a card, a CSV file imported on Allow. Fixed (every system): the frame rate counter, on by
default, covered the card's Allow and Deny; an import was refused, "the connection is not open:
ask for its schema first", where the kept catalog answered for the schema and so opened nothing:
it now opens it.

## Encrypted connections and SSH tunnels (2026-12-22)

`docs/databases.md`, step 16. Linux was tested against real servers; nothing of it was run on
macOS or Windows.

The system's roots (a connection with `verify-full` and no CA file, to a server whose certificate
a public authority signed, a managed PostgreSQL or MySQL say):

1. Windows: the roots are the system store's (`schannel`, Local Machine and Current User's
   "Trusted Root Certification Authorities"). The connect is encrypted ("TLS 1.3" in the Database
   tool's note); a root the user added to the store counts; one removed is refused with "not
   signed by an authority the system trusts".
   2026-12-22, on Windows 11: the roots load from the store (`tls::tests`, read only), and
   with `WEEP_TEST_TLS_HOST=<host:443>` a `verify-full` handshake through WEEP's own
   verifier takes a public host's chain against them and refuses the host's IP address with
   "is not for". No managed database was reached; the store was not changed, so an added or
   removed root is not checked.
2. macOS: the roots are the Keychain's (`security-framework`, the System Roots and the user's
   trust settings). As 1; also a root the user marked "Never Trust" in Keychain Access is
   refused.
   Seen 2026-12-22, on macOS 27.2: 150 roots load without an error and a public server is
   trusted by them. "Never Trust" not checked: the machine's trust settings were left alone.
3. Both: a CA file named with a Windows path (`C:\certs\ca.pem`) or `~/certs/ca.pem`; a client
   certificate and key exported from the system's store as PEM.
   2026-12-22, on Windows 11: `C:\certs\ca.pem` is kept as written and read as absolute;
   `~/certs/ca.pem` is the home's; `~\certs\ca.pem` was read as a folder named `~` in the
   workspace and is now the home's too on Windows (`connections.rs`, `resolve_path`, with a
   test). `secure`'s PostgreSQL and MariaDB tests pass in every mode with the scratch CA's
   Windows paths. A certificate exported from the store is not checked.

SSH (`ssh` is the system's OpenSSH client):

1. Windows: `where ssh` finds `C:\Windows\System32\OpenSSH\ssh.exe` (the optional feature
   "OpenSSH Client"); without it a tunnel says no `ssh` was found. A tunnel opens without a
   console window flashing (`CREATE_NO_WINDOW`), and closes with its connection: no `ssh.exe` is
   left in Task Manager after Disconnect, after the idle disconnect and after WEEP quits.
   2026-12-22, on Windows 11 (`secure`'s tunnel test, a scratch Win32-OpenSSH 10.0p2 `sshd.exe`
   as a plain user process on a high port: it runs so, key logins and `-L` work): WEEP starts
   `ssh` by its bare name, the first on `PATH` (here `C:\Program Files\OpenSSH\ssh.exe`,
   10.0p2; System32's 9.5p2 was tried by hand and tunnels as well). After the connection
   closes no `ssh.exe` forwards its port. A process holding a tunnel, killed as End task
   kills it, would leave its `ssh.exe` running: fixed, the tunnel's `ssh` now runs in a Job
   Object (`ssh.rs`, `weep_toolchain::job`), and the test kills such a holder and finds no
   `ssh.exe` left. `ssh -G` and `ssh-keyscan` were started without `CREATE_NO_WINDOW`: fixed.
   The idle disconnect and the window were not looked at.
2. Windows: Win32-OpenSSH runs `WEEP.exe` as `SSH_ASKPASS` (`SSH_ASKPASS_REQUIRE=force`): a key
   with a passphrase is asked for in WEEP's dialog, the passphrase is taken, and it is in the
   Credential Manager as `weep://connection/<key>/ssh`. Note whether the WEEP executable, a
   windowed program, hands its answer back on its standard output to `ssh` (the askpass path is
   the one most likely to differ there).
   2026-12-22, on Windows 11: it does. weep-db's `askpass` example is now a windowed program
   on Windows that attaches to its parent's console first, as WEEP's release build does; with
   `SSH_ASKPASS_REQUIRE=force` Win32-OpenSSH 10.0p2 (in the test) and 9.5p2 (by hand, with a
   stand-in of the same kind) run it, read the passphrase from its standard output and log
   in; a wrong one and none give "SSH did not take it" and "SSH asks: Enter passphrase for key
   ...". The dialog and the Credential Manager were not looked at.
3. Windows: the agent is the "OpenSSH Authentication Agent" service (a named pipe): `ssh-add` a
   key, choose "Agent and config", connect without a prompt. Known hosts are
   `%USERPROFILE%\.ssh\known_hosts`: an unknown host is asked about with its fingerprint, and
   "Trust and Connect" adds one line there (`ssh-keyscan.exe` is beside `ssh.exe`).
   2026-12-22, on Windows 11: the agent is not checked. Win32's `ssh-agent.exe` is the
   service alone (run by hand it wants to write the machine's registry), and a test key
   added there would stay in the user's agent; on Windows the test's `agent-host` names its
   key as a file. The unknown host (its fingerprint as `ssh-keygen -l` prints it), a wrong
   fingerprint refused and `trust` writing `[127.0.0.1]:<port>` ran against a scratch known
   hosts file named through `-F`, never the user's. Found and fixed (`ssh.rs`):
   `ssh-keyscan` is now the one beside the `ssh` in use (System32's 9.5p2 `ssh-keyscan.exe`
   fails against a 10.0 server, "choose_kex: unsupported KEX method
   sntrup761x25519-sha512@openssh.com", while its `ssh.exe` connects; those words are now in
   the refusal); `~` is `%USERPROFILE%` before `HOME` on Windows (Win32-OpenSSH's own rule;
   Git's shells set a `HOME`); a known hosts path with a space (`C:\Users\Ann
   Lee/.ssh/known_hosts`, as `ssh -G` prints it) is read whole. Win32-OpenSSH's `sshd` forwards
   `-L ...:localhost:<port>` to `::1` alone, so a database on 127.0.0.1 behind such a server is
   not reached by `localhost` (the scratch PostgreSQL listens on `::1` too on Windows).
4. macOS: `/usr/bin/ssh`; the agent is launchd's (`SSH_AUTH_SOCK` as WEEP was started: from the
   Dock, not a terminal); a key whose passphrase the Keychain keeps (`UseKeychain yes`,
   `AddKeysToAgent yes`) connects without WEEP's prompt. As 2 and 3 with `~/.ssh/known_hosts`.
   2026-12-22, on macOS 27.2, below the GUI: weep-db's `secure` tests pass with Apple's `ssh` and
   scratch `sshd`s. Fixed (every Unix): a killed WEEP left its tunnel's `ssh` running. Not
   checked: a passphrase kept by the Keychain, a start from the Dock. Two faults of the tests:
   OpenSSH since 9.8 refuses an address after a few failed logins (now off in the scratch
   server), and each PostgreSQL killed outright left one of macOS' 32 shared memory segments
   behind, until none started any more (now asked to quit first).
5. Both: an alias of `~/.ssh/config` with `ProxyJump` connects (after the jump host is known); a
   tunnel whose network goes (Wi-Fi off) ends within some 45 s (`ServerAliveInterval` 15, three
   misses) and the connection says it was lost.
   2026-12-22, on macOS 27.2, below the GUI: the `ProxyJump` tunnel opens; with the network
   stalled it ended after 59 s.

## The databases' work of 2026-12-22 joined (steps 16 and 17)

`docs/databases.md`, steps 16 and 17 and "The two lanes joined". Linux was tested against real
servers and seen under `xprobe.py`; nothing below was run on macOS or Windows.

Step 17:

1. Both: Copy as Markdown and Copy as SQL INSERTs (the grid's export menu) put text on the
   clipboard that pastes whole into Notepad or TextEdit and into another program; note the line
   ends (Windows: whether a paste into Notepad shows one row a line).
   2026-12-22, on Windows 11: not pasted (the GUI). What the export writes: CSV ends its rows
   `\r\n`, TSV, Markdown, SQL INSERTs and JSON `\n` (`export.rs`); the copy hands that text to
   gpui's clipboard unchanged.
2. Both: a CSV file with unsaved edits: the import form says "The file has unsaved changes" and
   Import waits; after Ctrl+S (Cmd+S) the count follows the saved file.
3. Both: a database file git ignores below the root (`db\development.sqlite3` on Windows) makes
   the Database tool show; a `node_modules` or a folder with a `CACHEDIR.TAG` is not walked.
   2026-12-22, on Windows 11: the walk (`ignored_database_file`, copied whole into a scratch
   program; the app crate was not built) finds `db\development.sqlite3` in a Windows tree and
   passes over a `node_modules` and a `CACHEDIR.TAG` folder holding database files. The tool
   showing is not looked at.
4. Both: the join hints (`1 ↔ 0..n`) draw their arrow in the editor's font; on Windows with
   Consolas or Cascadia, note whether `↔` falls back to another font and how it lines up.
5. Both: an agent's client over the MCP server (`.mcp.json` written by
   `weep/database/mcp/write-config`) calls `query_history` and `import_file`; the import's card
   shows its statements, Allow imports, and the notification says what was imported.
   2026-12-22, on Windows 11: `handshake`'s import and history test passes on a scratch
   PostgreSQL with `verify-full`, directly and through the scratch `sshd`'s tunnel; the card
   and the notification need the GUI.

Steps 16 and 17 together:

1. Both: the connection form's Test Connection on a tunnelled connection asks the questions
   Connect asks, in the same dialogs: an SSH host not in the known hosts (Trust and Connect adds
   one line to `%USERPROFILE%\.ssh\known_hosts` or `~/.ssh/known_hosts`, then the test goes on),
   and a key's passphrase (the answer is kept in the Credential Manager or the Keychain under
   `weep://connection/<key>/ssh` only when the box is ticked and the connection is saved).
2. Both: an agent's `create_connection` with `ssl` and `ssh` writes them as the form does (paths
   with backslashes on Windows kept as written); `edit_connection` that would lower `ssl.mode`,
   change `ssl.ca` of a checked connection or drop `ssh` is refused with words; a passphrase in
   any argument is refused.
   2026-12-22, on Windows 11: `handshake`'s tests of these pass, the CA named by its Windows
   path; a connections file with `C:\certs\ca.pem`, `~\certs\client.pem`, `keys\id_ed25519`
   and `db\development.sqlite3` is written back as written (a new lib test).
3. Both: a SQL file open on the workspace's only connection stays on it (the status bar item
   keeps its name) after an agent or a paste adds a second connection.
4. Both: the Database tool's note of an open encrypted and tunnelled connection reads
   "PostgreSQL 17.x, TLS, SSH" and its tooltip names the TLS version and the SSH host; at the
   panel's narrowest the row's name stays readable.

## Go

Built and seen on Linux only (`docs/go.md`, "What was seen"); nothing of it was run on Windows
or macOS. With Go 1.26 installed the usual way (the MSI into `C:\Program Files\Go`; on macOS
the `.pkg` into `/usr/local/go`, or Homebrew's), gopls and Delve on `PATH` or installed from the
links:

Windows:

1. A folder with a `go.work` and two modules: the status item "Go go1.26.x windows/amd64", the
   "Toolchains" selector listing `C:\Program Files\Go` (and each `%USERPROFILE%\sdk\go*`), a
   `go.roots` entry added by hand found.
   On Windows 11, 2026-12-22, library level (Go 1.26.1 from the MSI): discovery finds `C:\Program
   Files\Go` from `ProgramFiles`, its words `go1.26.1 windows/amd64` from its files; a
   `go.roots` entry naming the folder or its `go.exe` is the same toolchain; a GOROOT's `bin` on
   `PATH` and `~\sdk\go*` found in fake folders. Fixed: keys, names, `GOROOT` and `PATH` carried
   the verbatim `\\?\C:\…` of `canonicalize` (`~` never shortened it); now Windows' plain form.
   The status item and the selector need the GUI: not looked at.
2. gopls' install link and Delve's: each runs `go.exe install` into WEEP's folder (`GOBIN`) with
   no console window, and the installed `gopls.exe`/`dlv.exe` is found afterwards; the user's
   own in `%USERPROFILE%\go\bin` is found first (Delve) or after WEEP's (gopls).
   On Windows 11, 2026-12-22: `go install` with `GOBIN` a scratch folder put `gopls.exe`
   (v0.25.0) and `dlv.exe` (1.28.0) there; WEEP's own commands for it and its search for the
   `.exe` (Delve: `PATH`, `GOBIN`, `GOPATH\bin`, `~\go\bin`, then WEEP's folder) pass their
   tests; both installs and the probe set `CREATE_NO_WINDOW`. The click's install itself was not
   run. gopls' row has the toolchain kind `go`, so `servers::find` looks in WEEP's folder and on
   `PATH` and never in its `program_folders`: a `gopls.exe` in `%USERPROFILE%\go\bin` is found
   only through `PATH` (the MSI puts that folder on the user's `PATH`). Every system alike; not
   changed. weep-lsp's gopls tests pass against gopls v0.25.0, which answers `file:///C:/…` to
   WEEP's `file:///c:/…`; fixed: the gutter's implementation marks kept the item itself.
3. A run from `func main` (`go run .` in its module's folder), the Go tool's rows (`go vet
   ./...`): the findings `.\main.go:33:14: …` reach Problems with the backslash path; the
   paths with a drive letter (`C:\…\b.go:3:17:`) too.
   On Windows 11, 2026-12-22, Go 1.26.1: `go vet ./...` prints `main.go:6:14: …` and
   `app\main.go:6:14: …`, its compile errors after `vet.exe: ` (`vet.exe: ..\lib\b.go:3:23:
   undefined: y`), not `vet: `. Fixed: the reader (`weep-gomod`'s `TEXT_LINES`) took
   `vet.exe: lib\b.go` as the file; `vet.exe: ` is now a prefix. Backslash paths and a drive's
   colon read right (`C:\…\b.go:3:17:` is line 3, column 17; tested). Problems itself needs the
   GUI: not looked at.
4. Tests from the gutter and the Tests tool with subtests folding; Run with Coverage (the
   profile in `%TEMP%`, removed after); a failed build's lines in "(build failed)".
   On Windows 11, 2026-12-22: `go test -json` against the real `go` and testify v1.10.0 read
   into the tree, subtests under their tests, "(build failed)" with the compiler's place, rerun
   by `-run` (an argument, no shell: nothing to quote for `cmd.exe`). Go writes a panic's frames
   and testify's `Error Trace` as `C:/…/x_test.go:4`; fixed: held with `\`. Coverage's own run
   wrote its profile in `%TEMP%` and removed it (tested); fixed: it started `go` without
   `CREATE_NO_WINDOW`. The gutter and the tool need the GUI: not looked at.
5. Delve: a `go` row and a test debugged to a stop, goroutines, a slice paged; attach by pid
   (Windows needs no ptrace rule; Delve may need the console's privileges), the window closed
   while attached: the program runs on.
   On Windows 11, 2026-12-22, Delve 1.28.0: `tests/go.rs` 9 of 10 pass: `debug`, `test` and
   `exec` launches, a stop, 1024 of 10000 goroutines, a slice of 1000 paged, a panic, attach by
   pid, the session closed while attached (the program ran on). `dlv dap` listens on
   `127.0.0.1:0` (no Unix socket); the program is built in `%TEMP%\weep-dlv-…`, gone with the
   session. Delve checks the same user only on Linux, so on Windows any local user may connect
   to that port first. Fixed: attach never knew a Go process on Windows (the check read ELF from
   `/proc`); it now reads the PE file's build info. Fixed: a headless Delve's `substitutePath`
   `to` with `\` matched nothing; sent as Go records it (`C:/…`). Delve lowercases a mapped
   path's rest on Windows. Not fixed: Delve 1.28.0 sends `exited` (1.26.3 did not), which
   `conditions_hit_counts_log_points_and_function_breakpoints` says it never does. The
   Debug tool needs the GUI: not looked at.

6. The leftovers pass (2026-12-24, built and seen on Linux only; `docs/go.md`, "The leftovers
   pass"): with `"go.imports": true`, Reformat Code on a Go file organises its imports through
   gopls (CRLF files too: the edit is gopls' own, applied as any server's); the run icon on a
   `//go:generate` line runs that line alone (`go generate -run '^<line>$' <file>`: the pattern
   is one argument, no shell, but `go generate` itself splits the directive's words and starts
   the command, which on Windows must be a program on `PATH`, not a shell's builtin; a line
   holding a `"` or a `\` inside the pattern is the case to try); a literal subtest's row opens
   its own `t.Run` line (the read takes `\r\n` lines: the column counts chars from the line's
   start); Run with Coverage in a `go.work` root with a file of one module active covers that
   module (`Project::part_of` compares paths by prefix: a drive's letter in another case, or a
   module reached through a link, is the root's run as before); the build constraint's
   `go:build` in the text's colour and a struct tag's first value pink.

macOS (Intel and Apple Silicon): items 1 to 6, with Delve's own code signing (`dlv` from
`go install` is unsigned: macOS asks for the developer tools' permission on the first debug,
`DevToolsSecurity -enable`; note the words), the usual folders `/usr/local/go` and
`/opt/homebrew/opt/go/libexec`.

Seen 2026-12-22, on macOS 27.2 (Apple silicon, Rust 1.100), Go 1.26.10, Delve 1.27.2 and 1.28.0:
gopls, a panicking test, `main` run and debugged in the app; `tests/go.rs` passes. Developer mode
was on already, so macOS asked nothing. Fixed: a Go process was not recognised for an attach (no
`/proc`; now by its Mach-O build info), and a terminal's relative links ignored `cd`. Not checked:
the usual folders.

## C# and F#, rungs 5 and 6

Built and seen on Linux only (`docs/csharp.md`, "The join" and its "What was seen"); it
type-checks for Windows (`tools/windows/cross.sh check --workspace --all-targets`, 2026-12-22)
and nothing of it was run on Windows or macOS. With the .NET SDK 10 installed the usual way
(the installer into `C:\Program Files\dotnet`; on macOS the `.pkg` into
`/usr/local/share/dotnet`, or Homebrew's), a folder with a solution of a program, a library and
an xUnit test project:

Windows:

Seen 2026-12-22 on Windows 11 (x64) with the .NET SDK 11.0.101 alone (runtimes 6, 10 and 11;
net10.0's packs installed, so the net10.0 fixtures build): the library tests and the real
tools from a lane's worktree, no WEEP window opened. What needs the app stays open below.

1. The build tool's tool ".NET": the tree read from a `.sln` whose project paths are written
   with backslashes and from a `.slnx`; Build, Rebuild, Clean, Restore, Pack on a solution and
   a project in a run tab with no console window; MSBuild's lines
   (`C:\…\Class1.cs(25,31): error CS0029: … [C:\…\Lib.csproj]`) in Problems with the drive
   letter and the backslashes, each once.
   Seen 2026-12-22 on Windows 11: a `.sln` with backslashes and `..\`, and a `.slnx` with
   either slash, read as Windows paths (`solution::windows_solutions_paths_are_the_disks`).
   Restore, Build, Rebuild and Clean on a solution ran as the rows run them
   (`weep-dotnet/tests/real.rs`); a build's `CS0029` came back once, its path with the drive
   and backslashes (`messages::windows_lines_keep_their_drive_and_count_once` too). Pack was
   not run. Runs start with `CREATE_NO_WINDOW` (read in `process.rs`); no window was looked at.
   Fixed: the tests' `\\?\` folders (MSBuild read `\\?\C:\…` as `\\%3f\C:\…`, MSB4019).
2. The active solution: `dotnet/open-solution` writes `weep.dotnet.solution` with forward
   slashes; roslyn-ls is told it (`solution/open` with a `file:///C:/…` address).
   Seen 2026-12-22 on Windows 11: the address WEEP writes is `file:///c:/…`, the drive
   lowercase (`projects::a_windows_solution_is_opened_by_its_file_uri`). roslyn-ls 5.13 loaded
   a project told by `project/open` with such an address; `solution/open` to a real server and
   the file `dotnet/open-solution` writes were not checked (the app). Fixed: `DOTNET_ROOT` was
   `\\?\C:\Program Files\dotnet` (`canonicalize`): roslyn-ls, csharp-ls and FsAutoComplete then
   loaded no project and F# scripts failed with "Invalid URI". It is a plain path now.
3. D.12's guard: a project naming an SDK that is nowhere, built from the tree: the build fails
   in the resolver's own line and nothing is fetched (the global packages folder is
   `%USERPROFILE%\.nuget\packages` unless `NUGET_PACKAGES` names one; the install's `Sdks` are
   under `C:\Program Files\dotnet\sdk\<version>\Sdks`). The Restore link then restores.
   Seen 2026-12-22 on Windows 11: SDK 11 builds through the MSBuild server, which ignores
   `MSBUILDDISABLENUGETSDKRESOLVER`: 12 requests reached a local feed. Fixed: the guard also
   sets `DOTNET_CLI_USE_MSBUILD_SERVER=0`; then no request (`tests/real.rs`). The packages
   folder is `%USERPROFILE%\.nuget\packages` also where a shell sets `HOME` (fixed; it took
   `HOME` first). The Restore link is the app's and was not seen.
4. Package help in a `.csproj` with `weep.nuget.registryLookups` on: the hints, a completion,
   the cache under `%LOCALAPPDATA%` (WEEP's cache folder, `nuget\`); the user's `NuGet.Config`
   is `%APPDATA%\NuGet\NuGet.Config` (read for the "another source" refusal: add a source
   there and see both the help and the packages' check refuse).
   Seen 2026-12-22 on Windows 11: `user_config` is `%APPDATA%\NuGet\NuGet.Config`
   (`nuget::the_windows_user_config_is_under_appdata`). The hints, the completion and the cache
   folder were not seen (the app).
5. Coverage through coverlet's collector: the report's `filename`s are Windows paths; the
   stripes land on the right files.
   Seen 2026-12-22 on Windows 11: the report's `filename`s are Windows paths, each a file of
   the solution (`tests/real.rs`). The stripes were not seen.
6. The installs on a click: `dotnet tool install --tool-path` puts `ilspycmd.exe` into
   `%APPDATA%\weep\tools\ilspycmd` and `dotnet-ef.exe` into `…\tools\dotnet-ef`, with no
   console window, and each is found afterwards (`ilspy::find`, `ef::find` look for the
   `.exe`).
   Seen 2026-12-22 on Windows 11: `dotnet tool install --tool-path` puts ilspycmd 11.3 and
   roslyn-language-server 5.13 as `.cmd` shims, dotnet-ef 11.0.1 as `.exe`. Fixed: `ef::find`
   took only the `.exe`; both finds now take either (tests beside them). The click and the
   folder under `%APPDATA%` were not seen.
7. Show IL Code and Show Decompiled C#: the document in WEEP's cache opened read-only (the
   read-only attribute is set and cleared again for the next show; a document left open while
   it is rewritten). ilspycmd needs the runtime it was built for: note what it says with only
   a newer one.
   Seen 2026-12-22 on Windows 11: ilspycmd 11.3 showed IL and C# with runtimes 10 and 11
   installed (`rung6_tests`); only a newer runtime was not set up. A kept server document is
   read-only and replaced (`documents::a_kept_document_is_read_only_and_can_be_kept_again`).
   Fixed: the view's build and ilspycmd started with no `CREATE_NO_WINDOW`. The document in the
   app was not seen.
8. EF Core's commands: the two steps in a run tab, `dotnet-ef.exe` from the folder above, a
   local tool through `dotnet tool run`; a path with a space in the project's folder.
   Seen 2026-12-22 on Windows 11: dotnet-ef 11.0.1 over EF Core 10.0.2 added a migration and
   updated a SQLite database in a folder `My Blog` (`ef::tests`). The run tab was not seen.
9. The NuGet Packages tool: `dotnet list <sln> package --format json` read with CRLF output;
   a click on a row opens the reference's line; "Check Packages" from the tree.
   Seen 2026-12-22 on Windows 11: `dotnet list package --format json` is read (`packages`
   tests); a folder source prints as `C:/…/feed`, forward slashes. The tool was not seen.
10. F# Interactive: `dotnet fsi --nologo --readline-` on pipes with no console window; the
    sentinel found with CRLF line ends; Ctrl+C (there is no SIGINT on Windows: note whether
    Interrupt does anything, and that Restart always does).
    Seen 2026-12-22 on Windows 11: F# Interactive ends its own lines with CRLF on pipes; an
    entry's output kept a `\r` (fixed: CRLF read as LF, `sentinel::Crlf`). Interrupt does
    nothing and says to restart. `dotnet fsi` runs `dotnet exec fsi.dll` as a child that a kill
    left running (fixed: a Job Object; `ctrl_c_is_refused_in_words_and_a_kill_still_ends_all`).
11. A stack frame's link in a run's output: `in C:\…\Program.cs:line 12` (a drive letter's
    colon inside the path) opens the file at the line; the test jump between `Foo.cs` and
    `FooTests.cs`; Paste JSON as Classes from the Windows clipboard.
    Seen 2026-12-22 on Windows 11: `in C:\…\Program.cs:line 12` and a folder with a space are
    one link at the line (`links::a_windows_frames_drive_is_part_of_its_path`). The test jump
    joined `tests/FooTests.cs` onto the root with a `/` (fixed: part by part; compiled, not
    seen). The classes from JSON compile (`rung6_tests`); the clipboard was not seen.
12. Added 2026-12-24 (`docs/csharp.md`, "What was left, taken up"), seen on Linux only: Stop on
    a debugged `dotnet test` ends the run and its test host (look for `testhost` and `dotnet` in
    the process list), while Stop after an attach by pid leaves the program running; the Restore
    link on Roslyn's and FsAutoComplete's notices, and the errors gone once the server has
    started again; `C:\…\Bad.cs(4,26)` in a build's run tab a link at the place; a completion in
    `Directory.Packages.props`; whether `DOTNET_CLI_HOME` moves the user's `NuGet.Config` on
    Windows (WEEP does not follow it there).

macOS (Intel and Apple Silicon): items 1 to 12 with the paths' usual forms (the user's
`NuGet.Config` is `~/.nuget/NuGet/NuGet.Config`, WEEP's folders under `~/Library`), Ctrl+C in
F# Interactive as SIGINT, and the short `TMPDIR` .NET's sockets need (104 bytes there). Rung
4's debugger on Apple Silicon is netcoredbg 3.2.0-1092, installed on the click.

Seen 2026-12-22, on macOS 27.2 (Apple silicon, Rust 1.100), SDK 10.0.404 from Nix, in the app:
Roslyn's hints, a project run, netcoredbg installed on the click and stopping at a breakpoint, F#
Interactive and its Ctrl+C (fixed, every Unix: a console started where SIGINT was ignored could
not be interrupted). Packages, EF Core and coverage by the library tests only. Not checked: the
`.pkg`'s and Homebrew's SDK (read from made-up folders in tests), an Intel Mac.

## Java and Kotlin

Built and seen on Linux only (`docs/java.md`, "The join"); nothing of it was run on Windows or
macOS (the workspace type-checks for Windows, `tools/windows/cross.sh check`). With a JDK 21,
Gradle and Maven installed the usual way, Eclipse JDT LS on `PATH` (`jdtls`; it needs
`python3` there), and for Kotlin JetBrains' `kotlin-lsp`:

Windows:

1. A folder with a Gradle project and a Maven one: the status item "Java 21.x", the selector
   (`choose-jdk`, "Select JDK") listing `C:\Program Files\Java\*`, `Eclipse Adoptium`,
   `Microsoft`, `%USERPROFILE%\.jdks` and `JAVA_HOME`'s; a `java.runtimes` entry found; a new
   terminal's `JAVA_HOME`.
2. JDT LS starts with no console window (its launcher `jdtls` is a Python script: note what
   Windows needs to start it, `jdtls.bat` or `python jdtls`, and whether the row's program
   finds it); its state in
   `%LOCALAPPDATA%\weep\...\server-state`; **the guard**: `JAVA_TOOL_OPTIONS` holds
   `-Djdk.net.hosts.file=NUL` (check that no host resolves: the server's log says
   `UnknownHostException: services.gradle.org`) and `-Dorg.gradle.daemon.registry.base=<cache>\gradle-daemons`.
   A cache path with a space or a `'` in it (a user name with one) is written quoted
   (`docs/java.md`, "The leftovers, 2026-12-24"): check that the server starts, that
   `gradle-daemons\<version>\registry.bin` appears under it, and that a user's Gradle run
   starts a daemon of its own.
3. Runs: `gradlew.bat` and `mvnw.cmd` once their distribution is under
   `%USERPROFILE%\.gradle\wrapper\dists` or `%USERPROFILE%\.m2\wrapper\dists`, else
   `gradle.bat` and `mvn.cmd` from `PATH` (found through the resolver: a bare `mvn` must start
   `mvn.cmd`), Fleet's `maven.home` naming `bin\mvn.cmd`; a `main`'s run icon through the init
   script written under `%LOCALAPPDATA%`; `java Hello.java`.
4. Tests from the gutter and the Tests tool (Gradle's init script's lines, Surefire's reports),
   Run with Coverage for both (JaCoCo's XML read from `%TEMP%`), javac's `C:\…\A.java:5:
   error:` lines and Maven's `[ERROR] /C:/…/A.java:[4,13]` reaching Problems with their drive
   letters.
5. Debugging: java-debug's jar installed on the click into `%APPDATA%\weep\adapters`, a
   source file launched to a stop, a Gradle test with `--debug-jvm` attached at "Listening for
   transport dt_socket", `weep.jvm-attach`; the launched program's `JAVA_TOOL_OPTIONS` without
   the guard. Since 2026-12-24 (seen on Linux alone): a Maven test debugged with 5005 taken
   (`mvn.cmd` must pass `-Dmaven.surefire.debug=-agentlib:jdwp=…,address=localhost:<port>`
   whole: the argument holds `=` and `,`, which `cmd` splits unquoted); Stop on a Gradle or
   Maven session ending the build with its fork (`taskkill /T` on the wrapper's `cmd`; a
   process group on macOS) while a `weep.jvm-attach` session's JVM runs on; `java Bad.java`'s
   `Bad.java:3: error:` a link in the run tab (a drive letter in the path on Windows).
6. The build tool's tool: Gradle's and Maven's trees, "Reload project" (the listing file in the
   cache), "Download dependencies"; a wrapper not yet downloaded named in the tree.

Seen on Windows 11 (2026-12-22), library level, no WEEP window: JDK 21.0.12 (Temurin),
Gradle 8.14.4, Maven 3.9.12, JDT LS 1.58.0, java-debug 0.53.1, every JVM's home a scratch
folder. The status item, the selector, Problems, the gutter, the trees and every console
window stay open: they need the app.

- Item 1: the discovery test with fake `Program Files\Java`, `Eclipse Adoptium`, `Microsoft`
  and `%USERPROFILE%\.jdks` folders passes: all four found, `JAVA_HOME`'s first, a
  `java.runtimes` entry matched. Fixed: a JDK's home was `\\?\C:\…` (Windows' canonical
  form), and a JVM given it as `JAVA_HOME` or `user.home` refuses it (`Bad pathname`).
- Item 2: the row finds `jdtls.bat` (the launcher folder holds the Python script `jdtls`
  beside it), which starts `python`, which starts `java`. The live tests pass: diagnostics,
  completion, navigation, rename, a Gradle import offline. State under the cache's
  `server-state`. The log shows `UnknownHostException: services.gradle.org`; with
  `-Djdk.net.hosts.file=NUL` no host resolves and localhost still does. The import's daemon
  is listed in the cache's `gradle-daemons` and not in the user's registry, and is stopped
  after. Fixed: a kill or a drop of the server killed `cmd` alone, and `python` and `java`
  ran on; servers now run in a Job Object. Fixed: a cache path with a space dropped the
  registry option; on Windows it is now one double-quoted word, and JDK 21 and Gradle read
  it whole. The three live JDT LS tests at once miss the harness's 60 s for "ready" on a
  loaded machine; one at a time they pass. No console window checked.
- Item 3: a bare `gradle` and `mvn` start `gradle.bat` and `mvn.cmd` (the resolver tried
  `.exe` and the bare name only), `maven.home`'s `bin\mvn.cmd` is the program, `gradlew.bat`
  and `mvnw.cmd` once their distribution is present. The real runs pass: `java Hello.java`,
  a Gradle row and a `main`'s icon through the init script, Maven's main class, Kotlin's
  `main`. Fixed: the wrappers' home is now `USERPROFILE` before `HOME` (a Unix shell's
  `HOME` is another folder).
- Item 4: Gradle's init script lines, Surefire's reports and JaCoCo's XML read on real runs.
  `C:\…\A.java:5: error:` reads with its drive. Fixed: Maven's `[ERROR] /C:/…/A.java:[4,13]`
  was read as `\C:\…` and missed its file.
- Item 5: the jar's pin checks (SHA-256 matched). The live test passes: a launch to a
  breakpoint, a step, a hot code replace, an attach at "Listening for transport dt_socket",
  a detach. Fixed: a JVM waiting for its debugger was not seen as listening, since Windows
  let the probe bind its port beside it; the port is now looked up in the system's listener
  table. A launched program inherits the server's `JAVA_TOOL_OPTIONS` unless the launch
  sets it; the app's launch does (`debug_jvm.rs`), the test's does not. `--debug-jvm` from
  the gutter not run.
- Item 6: the tree's listing on real Gradle and Maven projects passes. "Reload project",
  "Download dependencies" and a wrapper not downloaded not seen.

macOS (Intel and Apple Silicon): items 1 to 6, with the JDKs of
`/Library/Java/JavaVirtualMachines/*/Contents/Home`, `~/Library/Java/JavaVirtualMachines`,
Homebrew's (`/opt/homebrew/opt/openjdk*`) and `/usr/libexec/java_home`'s answer against the
selector's list; `/usr/bin/java` with no JDK installed is Apple's stub (it opens a dialog:
note whether the probe's `java -version` shows one); WEEP's cache under `~/Library/Caches`
(no space in it: the registry option is said); the Kotlin server's own JDK passes Gatekeeper
or not.

Seen 2026-12-22, on macOS 27.2 (Apple silicon, Rust 1.100), JDK 21 (Zulu) from Nix, in the app:
JDT LS's hints, a `main` run and debugged, the selector. Gradle, Maven, JUnit and JaCoCo by the
library tests. With no JDK Apple's `/usr/bin/java` is now passed over by discovery (fixed), but a
`java-source-run` row and JDT LS' launcher still reach it. Fixed: reports naming `/private/...`
matched no file of the workspace; a debugged program that ended well was marked failed, java-debug
sending no exit code (every system). Not checked: Homebrew's JDKs. Kotlin's launchers are not
notarized.


## M13: a terminal's program status and safe closing

Built on macOS (2026-12-23) and looked at on Linux (2026-12-24, `docs/roadmap.md`, M13, "Seen
on Linux"); nothing of it was run on Windows. A reporting program for the checks is one line of
shell (PowerShell 7: `` "`e]7501;state=working:app=build`a" ``, then `Start-Sleep 600`; a POSIX
shell: `printf '\033]7501;state=working:app=build\007'; sleep 600`), with `blocked`, `done` and
`error` for `working`, `:progress=40` after the state for the bar, and `` `e]9;4;1;40`a `` for
OSC 9;4 in a terminal that has not heard a 7501 report.

Windows (ConPTY may swallow an OSC it does not know; part 1 hangs on this, so look first):

1. In the Terminal tool, the working report: the tab's icon gets the green dot, and the tab's
   tooltip reads "build: working" before the profile and folder. If nothing shows, try the OSC
   9;4 line (ConPTY knows that one) and note which of the two reached WEEP.
2. `progress=40`: a bar along the icon's bottom; `blocked`: a yellow dot; `error`: the red
   badge; `done`: a blue dot. `done` and `error` go at the first key typed in that terminal.
3. Windows has no foreground group: after Ctrl+C on the reporting line the green dot is expected
   to stay until another report or the shell's end (the roadmap's "to be tried"). Note what it
   does, and whether a `working` left over by a killed program is a nuisance.
4. The query: `` "`e]7501;?`e\`e[c" `` in PowerShell prints an answer that begins
   `]7501;?:states=idle,working,done,blocked,error` before the `[?6c`.
5. Closing: with `ping -t localhost` running, the tab's cross asks "Close the terminal?" naming
   the program or the profile (a shell is busy while it has a child process: Toolhelp's
   snapshot); at an empty prompt it closes without a question. Cancel leaves the keyboard in the
   terminal.
6. Close Terminal, then `tabs/reopen-closed-tab` (Ctrl+Shift+T) within 60 seconds: the same
   terminal with `ping` still printing (`$PID` the same); with
   `"weep.terminal.undoCloseSeconds": 5` and a wait of ten, a new shell in the folder the old one
   was in.
7. With `autoSave` off, an unsaved file and `ping` running: closing the window (Alt+F4) and
   Quit (Ctrl+Q) each ask once, "Save changes before closing?", its text ending with the
   program that will be ended.
8. A terminal's tab dragged among the editor's tabs: the same marks in the icon's place, the
   same question, and reopening puts it back there.
9. `"weep.terminal.statusNotifications": true`, another program's window active, a `blocked`
   report after `Start-Sleep 5`: one system notification "<workspace>: Terminal" with the
   program's words; a click on it brings WEEP forward with that terminal.
10. `idle` for `working` in the reporting line: while its `Start-Sleep` runs the tab's cross asks
    (nothing on Windows tells whose word an `idle` is, so an agent at its prompt is asked about
    too: note whether that is a nuisance), and at the prompt after Ctrl+C it does not.

Seen on Windows 11 (2026-12-28):

- 1, 2: ConPTY lets both OSCs through; every mark, bar and tooltip as written.
- 3: after Ctrl+C the green dot stays, as expected.
- 4: **no answer arrives.** The program reads ConPTY's own `[?61;...c` alone; OSC 11's answer is
  lost too, so ConPTY most likely drops what a terminal answers with an OSC. A program cannot ask
  WEEP there whether it knows 7501. Left so on purpose: written as key presses (`CSI ... _`, win32
  input mode) the answer does get through, but 35 to 50 ms after ConPTY's own answer to the `CSI c`
  sent with the query. By the draft the program has given up by then, and the late answer would be
  typed at whatever reads next, the shell's prompt. The draft lets a program report without asking,
  and those reports arrive.
- 5, 6, 7: as written (the wait with `undoCloseSeconds` was not tried).
- 10: the tab closes **without** asking: `Start-Sleep` runs inside PowerShell, and busy means a
  child process. So no script that is PowerShell alone is asked about, however long it runs.
- 8 and 9 were not tried.

macOS (the marks, the questions and the undo were seen there when it was built):

1. From the app bundle (`tools/macos/package.sh`), item 9 above: macOS delivers a notification
   only from a bundle, and asks for permission the first time.
2. Item 8 above: a terminal among the editor's tabs.
3. `cmd+q` from the Dock with a program running: it cannot be refused
   (`workspace/closing.rs`); note what is lost.

## Docker

Built and looked at on Linux (2026-12-27, `docs/docker.md`); nothing of it was run on macOS or
Windows. Docker Desktop is enough.

1. `WEEP_TEST_DOCKER=1 cargo test -p weep-docker` with a static Linux busybox named by
   `WEEP_TEST_BUSYBOX`; nothing named `weep-test-` may be left after it.
2. The tool with Docker Desktop stopped: "Docker is not running", not the raw error alone;
   started, the tree comes by itself within some seconds.
3. Stop on a `docker-run` row and on a `docker-compose-up` row: `docker ps` shows neither. On
   Windows the second goes through `docker compose stop`.
4. **No console window** on Windows from the lists, `docker events` or a stop.
5. Open Shell, and an inspection, whose file goes with its tab.
6. macOS: WEEP started from the Dock has a short `PATH`; is `docker` found?

Seen on Windows 11 with Docker Desktop 4.103 (engine 29.10.2, Compose 5.8.1), 2026-12-28:

- 1: 4 of 4, nothing left behind. The tests skipped themselves on Windows until that day; they now
  write the image's tar themselves, and `tests/live.rs` says where a busybox comes from.
- 2: with `DOCKER_HOST` naming a pipe that is not there: "Docker is not running", Docker's words
  under it. Docker Desktop itself was not stopped, so the tree's coming back was not seen.
- 3: the `docker-run` container is gone, one that ignores the signal too; Compose's two are
  stopped and stay in `docker ps -a`.
- 4, 5: as written. Start, the logs and a project's delete (asked first) too.
- Without Docker installed: "Docker is not installed".

## Shell

Built on Linux (2026-12-27, `docs/shell.md`); nothing of it was run on macOS or Windows.

1. `cargo test -p weep-syntax --test shell` and `cargo test -p weep-lsp bash::` with
   bash-language-server and ShellCheck installed (it says "skipped" without them).
2. Windows: a workspace with a harmless `shellcheck.exe` of your own in its root and a `.sh` file
   opened. It must **not** be started: the server names `shellcheck` bare, and Node.js looks in
   the working folder first unless `NoDefaultCurrentDirectoryInExePath` is set, which WEEP
   sets (`path.only`). Whether the Node.js in use obeys it was not tried.
3. Windows: no console window from ShellCheck or shfmt; the install on a click finds npm.
4. A script without an extension (`#!/usr/bin/env bash`) opens as Shell Script, with CRLF too.

Seen on Windows 11 (2026-12-28), bash-language-server 5.8.1, ShellCheck 0.12.0, shfmt 3.15.0: 1
passes with ShellCheck's part; 2, the planted `shellcheck.exe` was not started; 4 as written. Of
3 the card that offers the install was seen, not clicked.

## The HTTP client

Built and looked at on Linux (2026-12-24, `docs/http.md`); nothing of it was run on macOS or
Windows. A server of one's own is enough: `python3 -m http.server 8000 --bind 127.0.0.1`, and a
file `a.http` with `GET http://127.0.0.1:8000/`.

Both:

1. `cargo test -p weep-http` with `openssl` on `PATH`. `tests/tls.rs` says "skipped" without it;
   macOS's own is LibreSSL (the arguments name the curve and SHA-256 for it; passed on macOS
   27.2.1, arm64, 2026-12-27). On
   Windows the cancel test in `tests/server.rs` says "skipped: a full listen queue does not hold
   a connect here" where the system refuses such a connect.
2. The run icon on the request's line, its run (**no console window** on Windows: the launcher
   is WEEP's own GUI program and its output goes to the run tab), Stop on a server that does
   not answer: the tab ends at once and the launcher's process is gone.
3. "Open response" under the output: a read-only tab with the headers folded. Its file is under
   WEEP's cache (`~/Library/Caches/weep` on macOS, `%LOCALAPPDATA%` on Windows),
   `http-responses/`, and gone when the tab closes. On Windows a file another program holds
   open cannot be deleted: note whether one is ever left.
4. An HTTPS request to a server with a company's or mkcert's certificate, `weep.http.caFile`
   naming the authority's PEM file: answered. With the key set the roots are the file's and the
   **system store's** (macOS's keychain, Windows' certificate store): a request to a public
   host must still be answered.
5. A request file outside the workspace opened from the command line: its run icon, its run.

Seen on Windows 11 (2026-12-28): 2 and 3 as written, no file left behind; a public HTTPS host
answered (without `caFile`). 4 with a `caFile` and 5 were not tried.
