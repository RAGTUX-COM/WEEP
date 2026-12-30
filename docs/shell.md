# Shell

Built on 2026-12-27 on the lane `shell`: the bundled pack `packs/shell`, at rung 0 (text) for
Bash, fish and PowerShell and rung 1 (a server) for Bash alone. Zsh is an optional pack. This is the record: the
sources, the decisions, what was built, tested and seen, what is left and the points for the owner.

## Sources

- **Fleet 1.48**, run on `xprobe.py` displays 680 to 687 with Smart Mode off: the colours, folds,
  Symbols, Enter, which file is what (`docs/fleet-probe.md`, "Shell: the colours of a file"). Its
  themes have no key for a shell; it has no settings key, action or server for one.
- **The grammars**, below.
- **The servers**: bash-language-server 5.8.1 and fish-lsp 1.1.5, driven by a script on Linux,
  partly under `strace`, and read.

## Decisions

1. **One bundled pack**, `shell`, after `docker`: three rows, VS Code's ids `shellscript` and
   `powershell`, and `fish`, which VS Code has no id for. **Zsh is a pack of its own**, not
   bundled (the owner's decision, 2026-12-27: its grammar adds 6.2 MB to the binary); see "The
   Zsh pack".
2. **Files** by extension, by name (`.bashrc`, `PKGBUILD`, `.envrc`, …) and, for a file
   with no extension and no row, by its **`#!` line** (a row's `interpreters`), as Fleet does.
   Only the first 256 bytes of a regular file are read. `env pwsh` is PowerShell; Fleet says Shell.
3. **Fleet's colours as seen**, odd ones too: an option is the text's colour, so are `source` and
   `.`; `declare` and `local` are commands; an escape in a string is no other colour; the `$` of
   `${x}` and `$(x)` is a keyword's. PowerShell has another scheme: violet numbers, cyan
   operators, a string one colour with all it expands, only a Verb-Noun command a call.
   **fish** Fleet reads as Bash, with false errors; WEEP paints it by its own grammar in the
   shell's scheme.
4. **Folds, symbols and Enter are WEEP's**: Fleet has no fold and no symbol in any of the four. A
   function, a loop, a branch, a `case` and its patterns, a here-document, a class and a hashtable
   fold; functions (and PowerShell's classes and enums with their members) are symbols; Enter
   goes a level in after `then`, `do`, `else`, `case … in` and a pattern, and in fish after what
   opens a block. Fleet adds `fi`, `done` or `esac` below; WEEP does not.
5. **Syntax errors are not problems** in any of them; see "The grammars".
6. **bash-language-server is optional**, started when a script is opened, installed on a click
   through npm. Not for Zsh: it reads Zsh as Bash, and ShellCheck answers "only supports
   sh/bash/dash/ksh".
7. **ShellCheck follows no `source` line** (`shellcheckExternalSources` false; the server's own
   default is true). Followed, a line `. ~/.secrets` in a cloned script reads that file, and names
   from it show in the messages; `. /dev/zero` took ShellCheck to 1.7 GB in 3 s. Its note on each
   line not followed (SC1091) is left out. The price: a variable a sourced file sets is unknown
   to it. `weep.bash.shellcheckExternalSources: true` turns it on.
8. **What names a program, its arguments or an address is the user's own settings' alone**
   (`USER_ONLY`): with `shellcheckPath: "./x"` a repository's settings would run its own file, and
   shfmt's `-w` would write one.
9. **No server for fish.** fish-lsp asks fish to complete the commands a script names, and fish's
   completion for `make` runs `make -pRrq`, which runs the `$(shell …)` of the Makefile there. A
   request for semantic tokens on a script holding `make all` ran a repository's code, seen; so
   did hover and completion. No setting stops it. Started in an empty folder it ran none for
   `make all`, but completing `make -C /a/path ` still did. It also runs the user's `config.fish`
   for each fish it starts, 14 in one short session.
10. **No server for PowerShell**: PowerShell Editor Services was not looked at.

## The grammars

| | Grammar | In the binary | Files with an error |
| --- | --- | --- | --- |
| Bash | tree-sitter-bash 0.25.1 (MIT), crates.io | 1.4 MB | not measured |
| Zsh | tree-sitter-zsh 0.64.3 (MIT), crates.io | none; 6.2 MB when it was bundled | not measured |
| fish | ram02z/tree-sitter-fish `b7f1d68` (the Unlicense), vendored in `crates/tree-sitter-fish` | about 0.1 MB | 10 of 1,960 |
| PowerShell | tree-sitter-pwsh 0.38.1 (MIT; wharflab), crates.io | 2.0 MB | 180 of 3,066 |

The counts are raw: they include files written to be broken, since the shells' own parsers were
not asked which are valid.

- **Bash** misreads `[[ -n $x && $x =~ ^a ]]`. **Zsh** needs its own: Bash's grammar failed on 11 of
  14 snippets of Zsh's own syntax.
- **fish**: the published 3.6.0 has errors in 43 of the same files and reads `{ a; b }` wrongly. In
  a flat file of 10,000 lines (`complete` lines) a letter typed takes some 66 ms to parse, off the
  main thread; one made of functions 1.7 ms.
- **PowerShell**: tree-sitter-powershell 0.26.6 fails on 454 files, an empty one among them.
  sharpchen/tree-sitter-powershell `3f8f419` fails on 63 and is twice as fast, but it is a few
  weeks' work of one author, not on crates.io, and an endless loop in its scanner was fixed the
  day before this was written. The one to look at again.
- A text broken by an edit may be recovered otherwise when parsed again than afresh (seen of
  Bash's in `tests/trees.rs`); a text without errors comes out the same.

## The Zsh pack

`zsh` 0.1.0, in weep-site's `sites/weep/packs/hosted/zsh`: tree-sitter-zsh 0.64.3 as Wasm with
WEEP's own queries, the rows for Zsh's files and its `#!` line. Installed from the Plugins tab
(with the index on) or from its folder with `weep/install-pack`. Without it a `.zsh` file is
plain text; a `zsh` fence in Markdown is painted as Bash.

- It has the colours, the folds and the comment marks. As with every pack's grammar there are no
  symbols, Enter goes no level in after `then` or `do`, and what a here-document expands is
  painted as a variable, not as the string round it.
- Seen on `xprobe.py`'s display 694, the pack in the scratch config folder: `delta.zsh`'s colours
  are token for token those of the grammar while it was bundled, and a file with no extension
  and `#!/bin/zsh` is Zsh. Not tried: the install from the Plugins tab.
- The Wasm is 6.4 MB, built from the crate's source with the tree-sitter CLI 0.26.8 (`tree-sitter
  build --wasm`, some ten minutes); `weep --check-pack` loads it in about a second in a debug
  build.
- It needs a WEEP that knows `interpreters` and `syntax_errors` in a pack's row: 0.8.0 refuses
  it. So the site must not list it before the release that has them.

## What was built

| Where | What |
| --- | --- |
| `packs/shell` | the pack's two files |
| `crates/tree-sitter-fish` | the vendored grammar |
| `weep-syntax` | `shell.rs`: the queries, `marks` (what Fleet paints inside a token or over a whole string), folds, symbols, Enter; the Markdown fences `sh`, `bash`, `shell`, `zsh` (as Bash), `fish`, `powershell`, `pwsh`, `ps1` |
| `weep-lang` | `Language::syntax_errors` (a pack's grammar that misreads valid text), `Language::interpreters`, `of_shebang`; `of_file` reads the `#!` line |
| `weep-pack` | an interpreter another row has refuses the pack |
| `weep-lsp` | the row's `USER_ONLY` keys |
| `weep-toolchain` | the environment `path.only` |
| `weep`, `weep-settings` | the icon, the tui letters, snippets by VS Code's ids |

## Tests

- `crates/weep-syntax/tests/shell.rs`: the colours, symbols, folds, Enter; `tests/trees.rs`:
  random edits reparsed and highlighted against a fresh parse and tree-sitter-highlight.
- `crates/weep-lsp/src/bash.rs`: a workspace's settings name no program; against the real server
  (skipped without it): symbols, a definition, ShellCheck's warnings with a `source` line in the
  file. Run with nixpkgs' bash-language-server 5.6.0 and ShellCheck 0.11.0.

## Seen on screen

The debug build on `xprobe.py`'s displays 690 to 693, 2026-12-27, on the files Fleet was probed
with, each token's colour read from both editors' shots and compared.

- **Colours**: the first shots showed differences, since mended: `1..3`, `-3`, `default`, the
  ternary's `?`, a generic's brackets and a class's base in PowerShell; `${` and `$x` inside a
  string in Zsh; a pattern after `=~`, `0x1F`, `{1..3}` and `$(` after a blank in Bash.
- **What still differs**: a TODO in a comment has WEEP's own colour. In Bash the first word of a
  line that is a name alone (`x`) and a program after an assignment (`FOO=1 ./run.sh`) are
  commands, `-e` in `[[ ]]` is plain and the quotes of a quoted command are a string's. In Zsh
  `foreach`, `repeat` and `end` are keywords, commands to Fleet. In PowerShell the `/` of a path
  and the `--` of an option are plain, and `begin`, `process`, `end`, `hidden` and `static`
  outside a function or class are plain.
- **fish** was looked at, not compared: Fleet reads it as Bash.
- **The server** (5.6.0 with ShellCheck): its warnings at the line ends and in the corner's
  counts; without it, one notification with "Install into WEEP's folder", not clicked.
- **Enter** after `then` went a level in; Goto's "Symbols in File" listed both functions.
- **The tui skin**: `alpha.sh` and `zeta.ps1`, the letters `$` and `>`, the same colours.

## Left

- macOS and Windows: nothing was run there (`docs/platform-checks.md`, "Shell").
- A script known only by its `#!` line has the server too (2026-12-27, `served_language` in
  `workspace/smart.rs`), by the line as it was when the file was opened: a `#!` line typed into an
  open file counts once it is opened again.
- ShellCheck and shfmt do not come with the server's npm package. Without them it says nothing
  about a script and formats nothing, with a line in its log alone.
- `. /dev/zero` or a named pipe in a script: completion in the server reads the file itself and
  was held up 12 s, and past 25 s. A `.shellcheckrc` in the workspace with
  `external-sources=true` turns decision 7 back.
- nixpkgs' server (5.6.0) is older than npm's 5.8.1, which hardened its option completion.
- `#region` in PowerShell does not fold. Nothing runs or debugs a script from the gutter.

## For the owner

1. **fish-lsp**: left out for decision 9.
2. **Error rates**: checking the corpora against the shells' own parsers was refused by the
   session's automatic check, so none was measured for Bash and Zsh.
3. **Ctrl+/** writes `# ` at the line's indentation, as in WEEP's other languages. Fleet writes a
   bare `#` in column 0 in a shell script.
