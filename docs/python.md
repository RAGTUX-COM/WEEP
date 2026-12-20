# Python: the pack

Built on 2026-12-13 on the branch `lane/python`, in four lanes at once (the grammar, the
interpreter, the runs and tests, debugpy) and the language server's rung and the app's wiring
beside them. This is the record of the Python pack (`docs/roadmap.md`, "The packs", entry 5):
the decisions, each rung's status, what makes the tools show, what was seen, what is left and
what is out. Keep it current: a rung that gains or drops something says so in its section.

## Sources

- **No probe of PyCharm.** There is none beside the checkout (`../jetbrains-probe/` holds
  DataGrip, WebStorm and the platform) and none was made, so nothing of PyCharm is taken:
  no word, default, size, colour or picture. Where an IDE's behaviour is named below it is
  general knowledge (PyCharm's "Do not step into library scripts", its `.venv` first) and the
  choice is WEEP's, marked so.
- **Fleet 1.48's own data** (`tools/fleet-probe/out/`, `documentation.yaml.md` and
  `settings.txt`, read in the main checkout): the run.json types `python` (`file`, `module`,
  `arguments`) and `python-tests` (`targets`, `targetType`, `testFramework`, `arguments`), the
  keys `python.interpreters`, `python.extraPaths`, `python.useCommonExtraPaths`,
  `python.terminal.activateVirtualEnv`, `conda.executable`, `pipenv.executable`,
  `poetry.executable`, and the actions `python/console/new-tool`,
  `python/console/jump-to-tool` (Fleet's REPL, not built) and `run/run-anything/manage.py`
  (Django's, out). Fleet's `flask`, `fastapi` and `django` types are the frameworks' (out).
- **Fleet itself**, run headless under `xprobe.py` (display 243) on a Python file with Smart
  Mode off, for the colours (`docs/fleet-probe.md`, "Python: the colours of a file").
- **The tools, each run here** through `nix-shell`: Python 3.13.18 (and 3.12.16), basedpyright
  1.39.3 (on Pyright 1.1.409), Pyright 1.1.411, Ruff 0.15.14, uv 0.11.21, pytest 9.0.3,
  coverage 7.14.1, debugpy 1.8.20, gdb 17.2. Every claim below about a tool was checked by
  running it; the library tests run the real tools where they are on `PATH` and skip with a
  message where not.

## Decisions

1. **The type checker is a rule, not a name: basedpyright, else Pyright** (one row, `pyright`,
   two programs, the first found wins). Both are open (MIT) and installable into WEEP's folder
   on a click (both are npm packages, `basedpyright` also on PyPI); Pyright is the engine
   PyCharm itself offers. basedpyright answers what Pyright's own server leaves to Pylance:
   semantic tokens, inlay hints, the import code actions, docstrings for the builtins (tested:
   its `initialize` has `semanticTokensProvider` and `inlayHintProvider`, Pyright's has
   neither). pylsp (Jedi with plugins) was passed over: no type checking of its own, a plugin
   per feature, and it must be installed into each environment. ty, Pyrefly and Zuban, which
   PyCharm also offers, were not on this machine and are young; a row each later.
2. **Ruff's own server beside it** (`ruff server`, MIT), as ESLint is beside a TypeScript
   server: lint diagnostics with their fixes and the formatter (Reformat Code goes to the
   first server that formats, and Pyright has none). It reads the project's `pyproject.toml`
   or `ruff.toml` itself and lints with Ruff's defaults elsewhere, so it runs on every Python
   file; **optional**, a missing Ruff said once on the machine as information.
3. **Installs on a click**: basedpyright through npm (`npm install --prefix`, as the web
   servers), Ruff through **uv**, the second package manager the seam knows (`uv pip install
   --no-python-downloads --target <folder> ruff`; its programs land in the folder's `bin`,
   checked with a wheel made for the test, and uv downloads no Python). The project's own
   copy in its environment wins over WEEP's folder, which wins over `PATH`.
4. **The interpreter is the toolchain**: `weep_toolchain::python`, the third kind
   (`python.interpreters`, Fleet's key, lists more; the choice goes in `toolchains` per
   workspace). A bare `python` reads no `.venv`, so the detected interpreter is applied once a
   Python file is in the workspace (`follows_pin`, as Node's). Every Python process WEEP starts
   (the servers, a run, a test run, the debug adapter and its debuggee) goes through the
   resolver: the environment's folder first on `PATH`, `VIRTUAL_ENV` (`CONDA_PREFIX`) set, its
   programs by name, `python` and `python3` both the chosen interpreter.
5. **Detection, in order**: a workspace environment (`UV_PROJECT_ENVIRONMENT`, `.venv`, `venv`,
   `env`, `.env`, each with a `pyvenv.cfg` or `conda-meta`; one folder down when exactly one
   such is there); a `.python-version` pin (pyenv's and uv's forms, looked for from the root
   upward); `pyproject.toml`'s `requires-python` (PEP 440 specifiers, read by WEEP's own
   code); the first interpreter on `PATH`; the highest installed. Found from files alone: uv's,
   pyenv's (never its shims), asdf's, mise's and conda's interpreters and environments,
   `VIRTUAL_ENV`/`CONDA_PREFIX`, and `python3`, `python`, `python3.N` on `PATH`. A pin nothing
   satisfies is said with its install line (`uv python install 3.12 (or: pyenv install 3.12)`);
   WEEP installs nothing. The probe runs `<python> -I -c ...` with a 5 s timeout (an estimate),
   never a shim.
6. **Fleet's two types run as Python runs them**: `python` is `python <file> <arguments>` or
   `python -m <module> <arguments>` (`module` wins); `python-tests` is `python -m pytest` or
   `python -m unittest` with the targets, `testFramework` pytest when missing (pytest runs
   unittest's cases too, and a missing pytest says so where unittest would find nothing),
   `targetType` taken from the targets when missing. pytest's module targets become node ids
   where a `.py` file is found for them, else `--pyargs`; unittest's path targets become dotted
   names or `discover`. Fleet's `python.extraPaths` goes on `PYTHONPATH` for both, and for
   their debugging.
7. **The test reporter is WEEP's own**, as the web pack's are: a pytest plugin
   (`-p weep_pytest`) and a unittest runner (`python -m weep_unittest`), written to WEEP's
   cache `test-reporters/` beside the web reporters, speaking the same `##weep-test:` protocol
   on standard output, read by the same reader (one reader for six runners). The runners' own
   output (pytest `-v -rA`, unittest `-v`) is the fallback when the reporter never spoke.
   Nothing is written into the project that the user's own run would not write
   (`.pytest_cache` stays as pytest leaves it).
8. **The gutter's icons come from the syntax tree** through the runner seam: `test*` functions,
   `Test*` classes and classes deriving from a `*TestCase` with their `test*` methods; a file's
   framework is pytest where the project configures it, a `conftest.py` is on the way or the
   file imports pytest, else unittest where the file imports `unittest`, else pytest. **The
   main guard** (`if __name__ == "__main__":`) reaches the gutter the same way: the tree gives
   it as a call titled `__main__`, and the runner makes it a `python` row of the file (a run,
   not a test; the seam's one stretch, named here).
9. **debugpy over DAP, on its pipes** (`<interpreter> -m debugpy.adapter`), not as a server:
   its children need none (it listens for them on 127.0.0.1 itself and names the address in
   each child's `startDebugging`), and its launcher kills the debuggee's process group when
   the pipe closes, WEEP's crash included. The interpreter is the workspace's; a missing
   debugpy is found without starting anything (its `site-packages` read, `pyvenv.cfg`'s
   `include-system-site-packages` followed) and said with the line that installs it into that
   environment. `justMyCode` is `weep.debugger.skipDependenciesInStepping` (off by default,
   as for Rust and JavaScript); the debuggee gets `PYTHONUNBUFFERED=1` unless the row sets it.
10. **Enter after a block's head** goes one level in, after `return`, `pass`, `raise`, `break`,
    `continue` one level out (`weep_syntax::indent`, given to the editor through
    `weep_text::Cursor::newline_stepped`; an estimate, Fleet's unprobed).

## Rungs

| Rung | What | Library (no gpui) | App side | State |
|---|---|---|---|---|
| 0 Text | Highlighting on Fleet's keys, folds, brackets, symbols and outline, inheritance marks, `complete-statement`, the indent after `:`, comment marks, the icon, snippets | `weep-syntax` (`python.rs`, `indent.rs`), `weep-text` (`LineStep`) | `assets.rs`, `skin.rs`, `list_popup.rs`, `editor.rs` (Enter) | Built; colours measured against Fleet |
| 1 Smart | basedpyright or Pyright and Ruff on one file, under the interpreter | `weep-lang` (rows), `weep-lsp` (`servers.rs`' toolchain rows with an install, uv; `client.rs`' dotted own section; `python.rs` against the real servers) | none (`workspace/smart.rs` takes the rows) | Built and tested against the real servers |
| 2 Run | The interpreter as the toolchain, `python` rows, the main guard's icon | `weep-toolchain` (`python/`), `weep-run` (`python.rs`), `weep-settings` (`python.interpreters`, `python.extraPaths`) | `workspace/runs.rs` (`PYTHONPATH`) | Built |
| 3 Test | pytest and unittest in the Tests tool, the gutter's test icons | `weep-run` (`testing/python.rs`, `testing/python/`) | none (the seam's) | Built and tested against the real pytest and unittest; coverage left |
| 4 Debug | debugpy: a file, a module, a test, children, attach | `weep-dap` (`python.rs`, `tree.rs`' children over TCP) | `py_debug.rs`, `pack.rs` (`debug_start`, adapters found under the root) | Built and tested against the real debugpy |
| 5 Build | `pyproject.toml`, `requirements.txt` help (and the build tool's row, its tool, Coverage: `lane/py-build`) | `weep-pyproject` (`manifest`, `spec`, `installed`, `registry`, `help`), `weep-crates` (`toml` public), `weep-toolchain` (`python::site_packages`) | `pack.rs` (the help by its name, the lookups row), `settings_schema.rs` | Manifest help built (below); the build tool `lane/py-build`'s |

### Rung 0: text

tree-sitter-python 0.25.0 (MIT). Python's syntax errors are problems: the grammar follows the
language closely (match, `type` aliases, f-strings, decorators, async parse clean in the
tests). The colours were measured in Fleet (`docs/fleet-probe.md`, "Python: the colours of a
file"); what Fleet never showed is painted by analogy and listed there as estimates. A
docstring is `comment.doc`, as Fleet paints it, and an f-string's braces Fleet's
`string.formatItem` (a new row of the capture table). Symbols: classes, functions, methods,
properties (`@property` as a key; its setter and deleter only in the crumbs), module and class
assignments as variables and fields (the first assignment only; an upper-case name a
constant, PEP 8's convention being the only signal Python gives), `type X = ...` as a type;
nested definitions found by Goto, not listed in the tool (as JavaScript's and Rust's). All
symbol kinds are estimates: Fleet's Symbols tool was not seen on Python. Folds: a block from its
head's `:`, a multi-line string between its quotes, brackets. `complete-statement`: a head
gets its `:` and an indented line, open brackets and quotes closed, a plain statement opens the
next line, never a `;`. The file icon is WEEP's own outline "Py" (`weep/file-python`), `P` in
blue in the tui skin; snippets go by VS Code's id `python`, which `weep_settings`' list already
had.

### Rung 1: the servers

`crates/weep-lsp/src/python.rs` starts each row as the app does, on a workspace whose
environment lies outside it (so no checker finds it by itself): without the interpreter chosen
the checker cannot resolve the environment's package, with it chosen
(`weep_toolchain::activate`) it resolves it, reports the type error against its signature, and
hover and declaration lead into the environment's `site-packages`; WEEP's settings reach it
under `weep.basedpyright.*` (a dotted section the server asks for, `basedpyright.analysis`, is
now answered from the server's own section: `client.rs`); Ruff reports `F401`, offers "Remove
unused import" and formats. Three tests, `nix-shell -p basedpyright ruff python3`.

### Rung 2: the interpreter and the runs

The kind, its detection and environment are decisions 4 and 5. The app needed nothing new
for the status item, the "Toolchains" selector, the Settings page's Toolchains row and
`python.interpreters`: they read the kind. Its words "Select Python Interpreter..." and "Add
Python Interpreter..." follow Node's (Fleet's "Interpreter") and are estimates. Run rows and
the main guard's icon: decision 6 and 8. Poetry's and pipenv's environments (kept under a hash
of the project's path) are not found; `.tool-versions` is not read as a pin.

### Rung 3: tests

Decision 7 and 8. The tree's names are pytest's node ids split into rows (file, classes,
test; a parametrized test's id kept whole) and unittest's dotted ids. A failed comparison has
its two sides for Show Difference: pytest's `assert left == right` with `right` as the
expected (pytest prints `- right` / `+ left`), unittest's `assertEqual(first, second)` with
`first` as the expected. Rerun Failed reruns node ids (pytest) or `-k` patterns (unittest); a
file pytest could not collect is a row of its own, rerun whole. `debug_one` makes a `python`
row of the one test, debugged by debugpy. Not followed: `uv run pytest`, `poetry run pytest`,
pytest-xdist's workers (no places or sides there).

**Coverage** stands behind the build tool seam (`weep_cargo::build::BuildTool::coverage`), and
Python has no build tool, so it is not built. What it would take: pytest-cov's
`--cov-report=lcov:<out>` added to a plan (unittest under `python -m coverage run`, then
`coverage lcov`), read by the lcov reader that exists, as the web runners' coverage is.

### Rung 4: debugging

Decision 9. A `python` row launches its file or module, a `python-tests` row its framework's
module with its targets (read as its run reads them), a gutter icon's test its one test. Child
processes (`subprocess`, `multiprocessing`) are child sessions of the one session, as
js-debug's are: debugpy names the address in a `startDebugging` request (it sends its own
`debugpyAttach` only to a client that lacks that capability), and the tree connects there.
Exception breakpoints are debugpy's own filters (`raised`, `uncaught`, `userUnhandled`).
Attach by process id goes through gdb (on `PATH`, with ptrace allowed: Linux's Yama lets only
a parent trace unless the program allows it); a Python process is offered to debugpy in the
attach dialog when Python is present. Attaching to a debuggee that listens (`python -m debugpy
--listen`) is in the library (`python::attach_connect`) and has no row type: Fleet has none.
12 tests against the real debugpy (`crates/weep-dap/tests/python.rs`). The shape changes, each
small: `Client.many` (a session that may have children, not only a server's), a first session
that is a TCP link with no process, a first session with threads of its own keeping its
routing, the adapter's stdin closed after `disconnect` (debugpy waits for it).

### Rung 5: manifest help

Built on 2026-12-20 on `lane/py-help` (the build tool's row, its tool and Coverage are
`lane/py-build`'s, beside it). `pyproject.toml` and requirements files get what `Cargo.toml` and
`package.json` have, behind the same seam (`weep_crates::Helper`), in `crates/weep-pyproject`:
`manifest`, `spec`, `installed`, `registry`, `help`. The help is found by the build tool's name
`pyproject` (`weep_pyproject::manifest_help`, asked by `pack.rs` after cargo's and npm's), so it
shows on the files Python's row lists as `manifests` once that row names `build_tool =
"pyproject"`; nothing else in the app knows Python's manifests.

Decisions:

1. **What is read** (`manifest`). `pyproject.toml` through `weep_crates::toml`, the line-tolerant
   reader cargo's help has (made public; a quoted string followed by `==` is no longer taken for a
   `"key" =` line, which cut an array of PEP 508 strings short): `[project]`'s `dependencies` and
   `optional-dependencies`, `[dependency-groups]` (PEP 735; `{include-group}` passed over),
   `[build-system].requires`, `[tool.uv]`'s `dev-dependencies`, `constraint-dependencies` and
   `override-dependencies`. The strings are read as written (not unescaped), so the ranges hold
   and a marker's `\"` costs nothing. **Poetry's own tables are not read**: their values are
   Poetry's constraint language (`^1.2`, tables), not PEP 440, and Poetry 2 reads `[project]`;
   Poetry's and PDM's `source` tables are read, as other indexes. PDM's `dev-dependencies` are
   not read. A requirements file (any `.txt` or `.in` the row lists): a requirement a line, its
   own options (`--hash`) cut off, comments, `-r`/`-c` as places only, the index options kept,
   URLs, paths and `-e` lines as requirements that are no registry's (named by `#egg=` when
   given); a `\` continuation is not joined. Names compare by PEP 503.
2. **PEP 440 is `weep_toolchain::python::spec`'s**, the reader `requires-python` uses, not a
   second one. Choosing a release adds PEP 440's rule on top (`spec::best`): a pre-release only
   when a clause names one or nothing else matches. The update fix keeps each clause that
   already admits the version and rewrites the others with their operator and as many numbers
   (`==1.2.3` to `==3.0.1`, `~=1.2` to `~=3.0`, `==1.*` to `==3.*`, an upper bound `<2` to the
   next major `<4`); none for `!=`, `===` or a pre-release.
3. **The version in use** (`installed`): the `*.dist-info` (and `*.egg-info`) folders of the
   workspace's interpreter (`weep_toolchain::python::interpreter`, the chosen toolchain's, else
   the first on `PATH`), read by name, nothing run; `site_packages` moved from `weep-dap` to
   `weep_toolchain::python` for both. Else the nearest `uv.lock`, `pylock.toml` (PEP 751),
   `poetry.lock` or `pdm.lock` up to the workspace's root (one reader: all four list a table per
   package with `name` and `version`). `[build-system].requires` gets neither (pip and uv build
   in an environment of their own).
4. **PyPI's simple API in its JSON form** (PEP 691, `Accept:
   application/vnd.pypi.simple.v1+json`, PEP 700's `versions`, a release yanked when every file
   of it is), not the Warehouse JSON API: it is the standard every index speaks and carries what
   is read; it has no summaries, so completion rows have none. Cache: `pypi/simple/<name>.json`
   in WEEP's cache folder, the versions and yanks only, 30 minutes then revalidated with the
   `ETag` (estimate, as npm's).
5. **No name search**: PyPI has none to ask without scraping (XML-RPC `search` is gone, the
   search page is HTML, the simple index's root lists every project in tens of megabytes). Names
   are completed from the environment, the lock and WEEP's cache; versions after an operator from
   the project's releases.
6. **The hints and findings** follow npm's: the version in use and `latest: x`; an invalid
   specifier (error), an installed or locked version the specifiers refuse, no release matching
   (with the update), a newer release than the specifiers admit (with the update), every match
   yanked (with the update), a project PyPI does not have.

**The network.** Nothing is sent unless the caller passes `Network::On`, which the app does only
while `weep.pypi.registryLookups` is true in the user's own settings (the Settings row "Look up
packages on PyPI", beside cargo's and npm's, shown only where the build tool is present; a
workspace's settings file cannot turn it on). Then one `GET https://pypi.org/simple/<name>/` per
name, User-Agent `weep/<version>`, no credential. **Never asked**, not even the cache read: every
name of a manifest when another index is named anywhere pip, uv, Poetry or PDM would take it from
(the manifest's own `--index-url`, `-i`, `--extra-index-url`, `-f`/`--find-links`,
`--no-index`, those of the files it includes; `[tool.uv]`'s and `[tool.uv.pip]`'s `index-url`,
`extra-index-url`, `default-index`, `find-links`, `no-index`, `index`, `[[tool.uv.index]]`;
`[[tool.poetry.source]]`, `[[tool.pdm.source]]`; a `uv.toml`, another `pyproject.toml` or a
`pdm.toml` in the folders up to the root; `PIP_INDEX_URL`, `PIP_EXTRA_INDEX_URL`,
`PIP_FIND_LINKS`, `PIP_NO_INDEX`, `UV_INDEX_URL`, `UV_EXTRA_INDEX_URL`, `UV_DEFAULT_INDEX`,
`UV_INDEX`, `UV_FIND_LINKS`, `UV_NO_INDEX`, `PDM_PYPI_URL`; `PIP_CONFIG_FILE`, the machine's,
the user's and the environment's own `pip.conf`; the user's and the machine's `uv.toml`, PDM's
user config); a name `[tool.uv.sources]` gives a source; the project's own name; a URL or a
path. PyPI's own address in any of these is no other index. With lookups on, the hint says why
a name was not asked ("not looked up: --index-url in requirements.txt"). Tests run against an
index on 127.0.0.1 (`registry::tests::Server`); none reaches the network, and the help was not
tried against the real PyPI.

What is left: the real PyPI tried by hand; the files beside `requirements.txt` the row may not
list (`requirements-dev.txt`, pip-tools' `.in`) depend on the row's `manifests`; Poetry's tables;
uv's own cache (`rkyv`, not read) and pip's HTTP cache; `requires-python` of a release against the
project's (the simple API gives it per file); a release's summary in completion (not in the
simple API); a hint for a requirement whose marker excludes the interpreter.

## What makes the tools show

Rule 4, as built. Nothing of Python shows, runs or is read until a `.py`, `.pyi` or `.pyw`
file is in the workspace's index or root folder. A `pyproject.toml`, `requirements.txt`,
`setup.cfg`, `.python-version`, `uv.lock` or a `.venv` alone brings nothing (tested in
`pack.rs`, `nothing_of_python_waits_without_a_python_file`, and in `weep-lang`).

| Thing | Shows or runs when |
|---|---|
| The interpreter's status item, its rows in "Toolchains" and on the Settings page; the discovery's reads; the detected interpreter applied | A Python file is in the index |
| `python -I -c ...` (the probe) | Smart Mode on with a Python file present, or the selector opened; never a shim |
| basedpyright or Pyright, Ruff | A Python file opened in an editor with Smart Mode on; a missing Ruff said once on the machine |
| Tests and `weep/tests/*` | A Python file present (its row has a runner) |
| Run icons on tests and the main guard | A Python file opened; the project's configuration files read when it opens or is saved, nothing started |
| pytest, unittest, the reporters written to the cache | The user runs a test row or icon |
| debugpy, gdb | The user debugs a row or attaches to a Python process |
| Memory, Disassembly, data breakpoints | Not in a Python-only folder (debugpy is no native debugger) |

**The quiet test** as scenes (`quiet.py` over every Fleet scene against the commit before the
pack, `compare.py`'s verdicts) was **not run**. What was run instead: the pack's release build
opened on the Fleet fixture (`make-fixture.py`, no Python file) under `xprobe.py`, `main.rs`
opened, Smart Mode on, 25 s, under `strace -f -e trace=execve`, with basedpyright, Ruff,
Python with pytest and debugpy, and gdb all on `PATH`: the programs started were `git`,
`cargo` (and its wrapper), `rustc`, `rustup`, `rust-analyzer` and its proc-macro server, none
of the pack's (no `python`, `basedpyright-langserver`, `ruff` or `gdb`). And rule 4's
functions are held by tests (above).

## The network

Nothing of the pack reaches the network by itself. The manifest help asks PyPI only while the user's own `weep.pypi.registryLookups` is on, and never for a project that names another index (rung 5, "The network"). The installs on a click do (npm's registry
for basedpyright, PyPI through uv for Ruff), as the web servers' do; uv is told to download no
Python. The probe and discovery run nothing that installs (no pyenv, asdf or mise shim). No
test reaches the network.

## Ids of WEEP's own

In `docs/weep-ids.md`, "The Python pack": the settings prefixes `weep.basedpyright.*`,
`weep.python.*`, `weep.pyright.*`, `weep.ruff.*`; the cache files `test-reporters/weep_pytest.py`,
`weep_unittest.py`, `weep_protocol.py`; the folders `servers/pyright`, `servers/ruff` and
`adapters/debugpy` (a debugpy put there by hand is found); the toolchain keys `uv:<name>`,
`pyenv:<name>`, `asdf:<version>`, `mise:<version>`, `conda:<name>`; rung 5's setting
`weep.pypi.registryLookups` and the cache folder `pypi/`. No action id was added.

## What was seen

On Linux under `xprobe.py` (display 251, scale 2, scratch config and home), the pack's release
build on a fixture with a `.venv` (made with `--system-site-packages` from a Python holding
pytest and debugpy), `app/calc.py` with a main guard and `tests/test_calc.py`, with
basedpyright, Ruff and gdb on `PATH`, 2026-12-13 and 14.

| Surface | Fleet skin | tui skin |
|---|---|---|
| The file icon in the tree and the tab; Python's colours, folds' sticky head | Seen | Seen (`P`) |
| basedpyright's errors at the lines' ends, its inlay hints and semantic colours; Ruff's F401 warning | Seen | Seen |
| The status bar's "Python" and the interpreter's item "Python 3.13.18" | Seen | Seen |
| "Toolchains": "Add Python Interpreter...", the workspace's `.venv` checked, two interpreters from `PATH` | Seen | Not seen |
| Run icons on `test_*`, a `Test*` class and its methods, the main guard | Seen | Main guard's seen |
| A test run from its icon: the Tests tool's tree, the failure's assertion and place | Seen | Not seen |
| The main guard's icon running `python app/calc.py` in a run tab | Seen | Seen |
| A test debugged from the Tests tool: the stop at the breakpoint, the thread and frames, under the `.venv`'s interpreter | Seen | Not seen |
| The Symbols tool, `complete-statement`, Enter's indent, a `python` row's Debug, a child process's session, the attach dialog, a missing server's or debugpy's words, the installs' clicks | Tested | Not seen |
| macOS, Windows | Not seen | Not seen |

Found there: the fixture's first `.venv` broke while WEEP ran (the Nix store collected the
interpreter it linked to), and a test run said "Could not start: No such file or directory"
for the environment discovery had found when the workspace opened; discovery is not run again
on its own. Made anew the environment ran. Seen and not the pack's: the Debug tool's process
row shows the Rust monogram for every launched session (`debug_tool.rs`' `session_icon`, an
estimate since M8, the web pack's sessions too); the interpreters' rows in "Toolchains" are
told apart only by their paths.

## Left

- Rung 5's manifest help: what is left is listed in its part (above).
- Fleet's Python REPL (`python/console/*`), `python.useCommonExtraPaths`,
  `python.terminal.activateVirtualEnv`, `conda.executable`, `pipenv.executable`,
  `poetry.executable` (Poetry's and pipenv's environments are not found).
- debugpy into WEEP's own folder on a click (it needs pip and the network and has no pinned
  release to check); a row for attaching to a listening debuggee; `pathMappings`.
- The type checker's `python.analysis.extraPaths` from Fleet's `python.extraPaths` (only runs
  get it now).
- Windows and macOS: nothing of the pack run there (the layouts `Scripts`, `Lib/site-packages`
  and `.exe` are in the code).
- The `uncaught` exception filter id is also js-debug's, where it is off by default: one row in
  the Breakpoints tool for both, so after a JavaScript session Python's is not on by default.

## Out, and why

- **Django, Flask, FastAPI** (Fleet's `django`, `flask`, `fastapi` types and `manage.py`'s run
  anything): the roadmap leaves the frameworks out of the pack.
- **Jupyter notebooks**: their own decision (the roadmap's "Later or never").
- **What needs PyCharm's engine**: its refactorings beyond what the servers send, its own
  inspections, the scientific mode, the profiler's views, remote interpreters (SSH, WSL,
  Docker).
- **Downloading an interpreter** (rule 4): a missing one is said with its install line.
