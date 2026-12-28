# The web pack: a project's own checker

Built 2026-12-27. The servers report on open files; this checks the whole project on the
user's act: `tsc`, `vue-tsc`, `svelte-check` or `astro check`, whichever the project has, in a
run tab, its findings in the Problems tool. It was "Not taken yet" in `docs/web.md` and
decision 10 of `frameworks.md`.

## What it does

- A package's row in the npm tool has an action, **"Check 'app' (vue-tsc)"**: in its menu, and
  the play button on the row, as a Go module's row has `go build` and `go vet`. A package
  without a checker has none.
- The check is a `weep.web-check` row (`docs/weep-ids.md`), so it can stand in `run.json` too:
  `{"type": "weep.web-check", "name": "Check", "workingDir": "packages/app"}`. `checker` and
  `tsconfig` are optional.
- It runs under the workspace's Node.js in an ordinary run tab, with Stop and Rerun. Its
  findings are the Problems tool's build findings: each opens its file at its place, the next
  build or check replaces them, an edit of a file takes that file's away, and one that the
  server reports for an open file on the same line with the same first line is shown once.
- Nothing starts by itself: not on opening, on a save or with Smart Mode.

## Which checker

`weep_run::web_check::Checker::of`, from files alone:

1. From the package's folder up, the first `package.json` that lists a framework decides:
   `astro` takes `@astrojs/check`, `svelte` takes `svelte-check`, `vue` or `nuxt` takes
   `vue-tsc`. Each checks the project's plain scripts too.
2. Else, or where that framework's checker is missing, `tsc`.
3. Only one whose package is **listed** in a `package.json` at or above the folder and
   **installed** in a `node_modules` there or above, as Prettier is found
   (`docs/web/format.md`). A copy that is merely there for another tool is not the project's.
4. `tsc` and `vue-tsc` only beside a `tsconfig.json` or `jsconfig.json` of the package's own.

What starts is the package's `bin` script under `node`: never `npx`, never a download, and not
the shim in `.bin` (a `.cmd` on Windows). A project installed with Yarn's Plug'n'Play has no
`node_modules` and gets no check.

The choice is made when the projects are read, so after an install the tool's Refresh shows it.

## References, and leaving nothing behind

Tried on 2026-12-27 with TypeScript 3.9, 4.0, 4.9, 5.4.5, 6.0.3 and 7.1.2:

| Command | What happens |
|---|---|
| `tsc --noEmit` on a file with only `references` (Vite's) | Checks nothing and passes |
| `tsc -b --noEmit`, 5.4 | Refused (TS5094) |
| `tsc -b --noEmit`, 6 and 7 | Works for Vite's form and writes each project's `.tsbuildinfo`; between composite projects it reports TS6310 on the configuration in place of the dependent's errors |
| `tsc --noEmit -p`, `incremental` or `composite` project | Writes a `.tsbuildinfo` into the project |
| the same with `--incremental false` | TS6379 for a composite project; TS5069 (5.4) where the project names a `tsBuildInfoFile` |

So `-b` is not used. The references are followed by WEEP (`configs`: comments and trailing commas
read, circles and repeats once, a file that only references left out), and each project is
checked with `-p`, one after the other in one process. A failed one does not keep the next from
running, and the run's exit code is the first that failed. Past 50 projects the run says how many
it left out.

`tsc` and `vue-tsc` get `--noEmit --pretty false --emitDeclarationOnly false --incremental true
--tsBuildInfoFile <WEEP's cache>/web-check/<hash>.tsbuildinfo`. Every project tried takes these
together, nothing is written into it, and the next check is quicker. TypeScript 3 has no
`--noEmit` with `--incremental` and gets neither option. The run tab shows the short line
(`tsc --noEmit -p tsconfig.app.json`).

`astro check` first runs `astro sync`, which writes `.astro/` into the project. WEEP starts
`astro-check`, the program of `@astrojs/check` that does the checking, so nothing is written and
the project's `astro.config` is not run.

## The forms read

`weep_npm::check::Reader`, behind `pack::TextMessages::WebCheck`. `TextLines` was not stretched to
it: its forms are one line each, and here a message goes on over indented lines and
svelte-check's are JSON.

| Tool | Asked for | Form |
|---|---|---|
| `tsc`, `vue-tsc` | `--pretty false` | `file(line,col): error TS2322: message`, the rest of the message indented under it |
| `astro check` | `--minimumSeverity warning` | TypeScript's coloured form, `file:line:col - error ts(2322): message`; there is no other. Its hints are left out: they are printed with the word "warning" |
| `svelte-check` 3.4 on | `--output machine-verbose` | A time, then a JSON object, with the code, places from 0 |
| `svelte-check` before | `--output machine` | A time, `ERROR "file" line:col "message"`, no code |

Files are taken against the folder the check runs in, `..` resolved; on Windows `/` and `\`
and another drive's whole path are read. The Problems tool shows `ts 2322` or
`svelte css_unused_selector`, the words the servers use. The run tab shows a check's lines
without their colour codes. A `command` row that names a checker itself (`tsc`) is read too.

## Files

| File | Owns |
|---|---|
| `crates/weep-run/src/web_check.rs` | The row: which checker, its script, the configurations, the command line |
| `crates/weep-npm/src/check.rs` | The reader of the four tools' output |
| `crates/weep-npm/src/project.rs` | The package row's action |
| `crates/weep/src/pack.rs`, `run_tool.rs` | `TextMessages::WebCheck`; its lines shown without colour codes |

## Tests

The reader runs on output captured from the real tools (`crates/weep-npm/tests/checkers/`). The
live tests make a small project, start the check the npm tool offers and compare the findings
and the project's files before and after. They need `node` and a `node_modules` holding
`typescript` and, each for its own, `vue` and `vue-tsc`, `svelte` and `svelte-check`, `astro` and
`@astrojs/check`; without them each says it was skipped:

```sh
# once, with a scratch HOME and npm_config_cache
npm install typescript@6 vue vue-tsc svelte svelte-check astro @astrojs/check
cargo test -p weep-npm --no-run
nix-shell -p nodejs --run 'HOME=<scratch> XDG_CACHE_HOME=<scratch>/cache \
  WEEP_TEST_NODE_MODULES=<folder>/node_modules target/debug/deps/weep_npm-<hash> check::'
```

On 2026-12-27, Linux: the live tests passed with TypeScript 6.0.3, vue-tsc 3.4.5, svelte-check
4.8.2 and @astrojs/check 0.9.12 together, and `tsc`'s two with 5.4.5 and with 7.1.2.

## What was seen

Under `xprobe.py`, a Vue project in Vite's form (two referenced projects) with a second package,
vtsls running, on 2026-12-27:

| Surface | Fleet skin | tui skin |
|---|---|---|
| The package row's play button; its menu with "Check 'shop' (vue-tsc)" | seen | the button seen, the menu not looked at |
| The run tab: a line before each project's findings, the failed badge | seen | the tab's badge only |
| Problems: the findings by file with `ts 2339 :7:11` | seen | seen |
| A closed file checked, then opened: vtsls' two errors and the check's shown once | seen | seen |
| A click on a finding opens the file at its place | seen | not looked at |
| A check of the second package replaces the first's findings | seen | not looked at |

`svelte-check` and `astro check` ran in the live tests only, not in the app.

## Left

- A composite project whose references are not built yet: `tsc -p` reports TS6305 ("Output file
  … has not been built from source file") where it imports them, and checks them from their last
  build otherwise. Building them would write into the project, so it is left to the user.
- An error that names no file (`error TS18003: No inputs were found …`) shows in the run tab
  alone.
- A checker started through a script (`npm run typecheck`) is not read.
- One build's findings at a time: checking a second package replaces the first one's, as two Go
  modules' do.
- Columns are TypeScript's, in UTF-16 units; after a character outside the basic plane a click
  lands beside the place.
- SvelteKit's and Nuxt's generated types (`.svelte-kit/`, `.nuxt/`) are the project's own to
  make (`svelte-kit sync`, `nuxi prepare`); without them the checkers say so.
- Windows and macOS: not run there. For Windows the two crates type-check, and the reader's and the
  row's tests (its path forms among them) pass under Wine, where the real tools were not run.
