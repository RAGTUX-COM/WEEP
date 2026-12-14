# What to look at on Windows and on macOS

The packs were built and seen on Linux. On Windows and macOS CI runs the library tests (on
Windows not weep-dap's tests against a real adapter) and nothing has been looked at. This is
the list that closes "unseen" for the databases, web, and C and C++ packs: each item an
action and what should be seen. Where it is not, note what was seen instead, beside the item.

What was done from Linux (2026-12-13), so it is not looked for again: the whole workspace,
the app with gpui included, type-checks for `x86_64-pc-windows-gnu` and clippy finds no error
there (`tools/windows/cross.sh`); the gpui-free crates type-check for `aarch64-apple-darwin`;
the Windows-only tests of the Job Object, the named pipe and the formatter's job passed under
Wine, which is not Windows.

Use a release build (`tools/windows/package.ps1`, `tools/macos/package.sh`) and a scratch
config folder: `WEEP_CONFIG_DIR` set to an empty folder.

## First, the tests CI leaves out

- **Windows**, with Node.js, js-debug (on `PATH`, or WEEP's install from the notification)
  and Chrome or Edge: `cargo test -p weep-dap --test js`. Expected: every test passes or says
  why it skipped. These are the first runs of js-debug over a named pipe (the review's B5).
  `cargo test -p weep-dap --lib server::` and `cargo test -p weep-toolchain job::` (CI runs
  them too) are the named pipe's and the Job Object's own tests.
- **macOS**, with the same tools: `cargo test -p weep-dap --test js`.

## Web

Windows:

1. Debug a `node` row with a breakpoint (Run & Debug). It stops there. While it is stopped,
   in PowerShell: `Get-ChildItem \\.\pipe\ | ? Name -like 'weep-dap-*'` lists one pipe,
   `weep-dap-<WEEP's process id>-<n>-<16 hex digits>`, and
   `Get-NetTCPConnection -State Listen -OwningProcess <id>` for the js-debug `node` WEEP
   started (Task Manager's Details, its command line ends in the pipe's name) lists nothing.
2. Stop the session: `Get-Process node` shows neither js-debug's nor the program's `node`.
3. Debug it again, and while it is stopped end WEEP from Task Manager (End task). Within a
   second `Get-Process node` shows neither, and the pipe is gone (B6: the Job Object).
4. Debug a Vitest test from its run icon (the runner's fork is a child session, a second
   connection to the pipe). It stops in the test.
5. Debug a `browser` row (Edge or Chrome). It stops in the page's script; Stop closes the
   browser; ending WEEP from Task Manager closes it too. If the browser does not start at
   all, note it: running inside the job is the new thing.
6. Set `WEEP_DAP_TCP=1` before starting WEEP and debug the `node` row again: it stops, and
   `Get-NetTCPConnection` now lists js-debug's port on 127.0.0.1.
7. Open the attach dialog (a `nodeAttach` row with no `pid`, or the attach action). The
   process list shows; no console window flashes up (`tasklist`).
8. With `vscode-langservers-extracted` not installed and `npm` on `PATH`, open an `.html`
   file and click the notification's "Install into WEEP's folder". No console window
   appears; "Installed …" follows and the HTML server answers (completion after `<`).
9. A project with Prettier in `node_modules` and `editor.formatOnSave` on: save a badly
   indented `.ts` file. It is reformatted; no console window flashes; afterwards
   `Get-Process node` shows no `node` left by Prettier.
10. The closing pass' Fleet-skin list (`docs/web.md`, "The closing pass", "Seen") in one
    go: the npm tool and a script run from it, `package.json`'s hints, HTML and CSS
    completion and rename, the Tests tool with Jest, Coverage on a Vitest project, the
    Toolchains selector with an `.nvmrc` (nvm-windows' versions listed).

macOS:

1. Debug a `node` row. It stops; while stopped `ls -ld "$TMPDIR"/weep-dap-* /tmp/weep-dap-*`
   shows one folder, `drwx------` (under `$TMPDIR`, or `/tmp` where that path is too long for
   a socket); after Stop the folder is gone.
2. Debug it again and `kill -9` WEEP while it is stopped. Within a second `pgrep -fl node`
   shows neither js-debug nor the program (the watchdog).
3. Items 4, 5, 8, 9 and 10 above (`pgrep -fl node` for `Get-Process node`; no console window
   to watch for).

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

macOS (Keychain Access, the login keychain): items 1 to 6. Also note whether macOS asks to
let WEEP use the keychain item after a rebuild (an unsigned build is a new program to it).

## C and C++

Windows (LLVM's installer: clangd and lldb-dap on `PATH`):

1. A folder with `compile_commands.json`, a `.c` and a `.cpp` file: errors underlined,
   completion, go to declaration in both; one `clangd.exe` for the folder.
2. `"lsp.clangd.arguments": ["--compile-commands-dir=<a build folder>"]` in the user's
   settings, the database moved there: clangd finds it (the errors stay right).
3. A file `x.C` opens as C (C's colours, clangd's C diagnostics).
4. Build a program with `clang -g -o hello.exe hello.c`, a `command` row naming
   `hello.exe`: Debug it from Run & Debug. It stops at a breakpoint with its variables.
5. If an `lldb-python` folder sits beside `lldb-dap.exe` (LLVM builds that link one Python):
   the debugged program prints its `PATH` without that folder (commit `77d3142`).

macOS (Xcode's command line tools):

1. Items 1 to 3, with Xcode's `clangd` (`xcrun --find clangd`, put on `PATH`).
2. Item 4 with `clang -g -o hello hello.c`: lldb-dap is found through `xcrun` without being
   on `PATH`.
