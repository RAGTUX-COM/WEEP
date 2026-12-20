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
| 3 Test | pytest and unittest in the Tests tool, the gutter's test icons | `weep-run` (`testing/python.rs`, `testing/python/`) | none (the seam's) | Built and tested against the real pytest and unittest; coverage through rung 5's build tool |
| 4 Debug | debugpy: a file, a module, a test, children, attach | `weep-dap` (`python.rs`, `tree.rs`' children over TCP) | `py_debug.rs`, `pack.rs` (`debug_start`, adapters found under the root) | Built and tested against the real debugpy |
| 5 Build | The project in the build tool's tool, Coverage; `pyproject.toml`, `requirements.txt` help | `weep-pyproject` (`project`, `cover`, `manifest`, `spec`, `installed`, `registry`, `help`), `weep-lang` (`manifest_alone`), `weep-crates` (`toml` public), `weep-toolchain` (`python::site_packages`) | `pack.rs` (`build_tool_named`, `build_tools_among`, `Present::reads_manifest`, the help by its name, the lookups row), `workspace/manifest.rs` and `workspace/cargo.rs` (help and places wait for presence), `settings_schema.rs` | Built; the project and Coverage tested against the real pytest, pytest-cov and coverage, the help against a local index |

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

**Coverage** stands behind the build tool seam (`weep_cargo::build::BuildTool::coverage`), on
the `pyproject` build tool (rung 5, `weep-pyproject/src/cover.rs`). A `python-tests` row (the
one at the caret's run icon, else the last run) is covered as its run resolves: pytest gets
`--cov=. --cov-branch --cov-report=lcov:<scratch>` after `-m pytest`; unittest's `-m unittest`
becomes `-m coverage run --branch --source=. -m unittest`, then `python -m coverage lcov -o
<scratch>`. What is measured is the folder the tests run in, unless the project's coverage
settings name a `source` or `source_pkgs` (`.coveragerc`, `[tool.coverage.run]`,
`[coverage:run]`), in which case bare `--cov` (and no `--source`) leaves it to them. (Seen on
screen first with bare `--cov`: coverage.py took a Nix Python's standard library for the
project's and the table listed hundreds of its files.)
Without a row, every test of the project: pytest where the project configures it or the
interpreter has it, else unittest's discovery. Both run under the workspace's interpreter with
coverage.py's data file in the scratch folder (`COVERAGE_FILE`), so nothing is left in the
project, and the project's own `[tool.coverage]` or `.coveragerc` applies (its omissions).
The report goes through the lcov reader that exists (paths against the folder
it ran in), as the web runners' coverage does; branches give the gutter's partial lines; failed
tests still cover, said under the table. A missing pytest-cov or coverage.py is found first
(`importlib.util.find_spec` by the interpreter, `-I`) and said with its install line
(`python -m pip install pytest-cov (or: uv add --dev pytest-cov)`); nothing is installed.
`python.extraPaths` does not reach a coverage run (only runs and debugging get it).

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

### Rung 5: the project and its manifests

Built in two lanes from `python-close`: `lane/py-build` (2026-12-20: the build tool
row, the project and Coverage) and `lane/py-help` (the manifests' version help over PyPI on the
`weep_crates::Helper` seam, registered under the same build tool name, `pyproject`), merged on
`python-close`.

#### The project

**The row.** `python` has `build_tool = "pyproject"` and `manifests = ["pyproject.toml",
"requirements.txt"]`, with `manifest_alone = false`: a new field of the language row (and of
the pack format) saying that a manifest alone does not make the language present. Every other
row keeps it on (a `Cargo.toml` is Rust's before any `.rs` file). With it off,
`weep_lang::present` takes no Python from a manifest, `pack::build_tools_among` reads the row's
manifests only where a Python file is among the workspace's files, and
`Present::reads_manifest` keeps the manifest help and a manifest's run icons away from a
`pyproject.toml` in a workspace without one (`workspace/manifest.rs`, `workspace/cargo.rs`).

**Which requirements files count.** Only `requirements.txt` is a manifest. The seam's manifest
finding (`weep_cargo::build::discover`) matches whole file names, and a folder holding only
`requirements-dev.txt` or `requirements/base.txt` is a set of pins for some other project's
folder far more often than a project of its own. So `requirements-*.txt`, `requirements_*.txt`
and the `.txt` files of a `requirements/` folder are read as part of the project of their
folder (rows that install them), never as manifests: such a folder without a `pyproject.toml`
or `requirements.txt` shows nothing. (Decision; the seam would need globs to do otherwise.)

**The forms.** Fleet has no Python project tool (its data names only `python.*`,
`poetry.executable`, `pipenv.executable`) and PyCharm was not run, so each form below is the
plainest on the common tool's shapes, WEEP's own (words listed in `docs/fleet-probe.md`,
"Python: the project and Coverage"):

- A package's row: `[project] name` (else its folder's), its version (or `dynamic`), the
  build tool's icon (Python's file icon; `▽` in the tui skin).
- **Entry points** (`[project.scripts]`, `gui-scripts`): a row each with Run and Debug. Both
  start Fleet's `python` row on the console script the project's install put into the
  workspace's environment (the chosen toolchain's program of that name), so it runs, and is
  debugged by debugpy, as typing its name in the activated environment does. Where the
  project is not installed there, Run calls the entry point through `python -c "import sys;
  from m import f; sys.exit(f())"` in the package's folder (a `src` layout's `src` first on
  `PYTHONPATH`, as an editable install would make it importable), and Debug says it cannot
  debug that (the existing notification); an entry that names a module alone is `python -m`.
- **Install** (a row, Run only, never started by itself): `uv sync` where the project uses uv
  (`uv.lock`, else a `[tool.uv]` table), with `--package <name>` for a uv workspace's
  member, else `python -m pip install -e .` (Fleet's `python` row on pip's module). It reaches
  the network: only the user's click starts it.
- **Optional dependencies** and **dependency groups** (PEP 735): check boxes under a group row
  each (the seam's form fits: they are choices of what the install adds). They change the
  install's line: `--extra <name>`, and for uv `--no-default-groups --group <name>` when the
  groups differ from uv's defaults (`dev`, or `[tool.uv] default-groups`, whose boxes start
  on); for pip `.[a,b]` and `--group <name>` (pip 25.1 and later). Two presets in the "⋯" menu:
  everything, and the defaults. The choices are kept in `layout.json`'s `buildChoices` under
  the key `pyproject` (`docs/weep-ids.md`).
- **Requirements files**: a row each ("N packages"), whose Run installs it: `python -m pip
  install -r <file>` where the environment has pip, else `uv pip install -r <file>` where uv is
  on `PATH` (an environment uv made has no pip); never by itself.
- **Several projects**: every `pyproject.toml` and `requirements.txt` below the root is read,
  shallowest first (the seam's); a uv workspace's members (`[tool.uv.workspace] members`, less
  `exclude`) are nested under its root and not read again. Nothing under `.venv`, `venv`,
  `site-packages`, `.tox`, `.nox`, `__pypackages__` or `node_modules` is a project.

Reading starts no process (the `toml` crate on the files); a file TOML refuses is the tool's
error with its line. Poetry's and PDM's own tables (`[tool.poetry]`) are not read: such a
project shows by its folder's name, and its install is pip's (PEP 517 through its backend).
Coverage is under rung 3.

#### Manifest help

`pyproject.toml` and requirements files get what `Cargo.toml` and `package.json` have, behind the
same seam (`weep_crates::Helper`), in `crates/weep-pyproject`: `manifest`, `spec`, `installed`,
`registry`, `help`. The help is found by the build tool's name `pyproject`
(`weep_pyproject::manifest_help`, asked by `pack.rs` after cargo's and npm's), so it shows on the
files Python's row lists as `manifests`, and only where a Python file is present
(`Present::reads_manifest`); nothing else in the app knows Python's manifests.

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
`pack.rs`, `nothing_of_python_waits_without_a_python_file`: no build tool's tool, Coverage,
manifest reading or help, beside a Rust project too; and in `weep-lang`).

| Thing | Shows or runs when |
|---|---|
| The interpreter's status item, its rows in "Toolchains" and on the Settings page; the discovery's reads; the detected interpreter applied | A Python file is in the index |
| `python -I -c ...` (the probe) | Smart Mode on with a Python file present, or the selector opened; never a shim |
| basedpyright or Pyright, Ruff | A Python file opened in an editor with Smart Mode on; a missing Ruff said once on the machine |
| Tests and `weep/tests/*` | A Python file present (its row has a runner) |
| Run icons on tests and the main guard | A Python file opened; the project's configuration files read when it opens or is saved, nothing started |
| pytest, unittest, the reporters written to the cache | The user runs a test row or icon |
| debugpy, gdb | The user debugs a row or attaches to a Python process |
| The build tool's tool (named "Python") and Coverage; `pyproject.toml` and `requirements.txt` read as projects (at the root and below), their help | A Python file is in the index; a manifest alone shows nothing (`manifest_alone = false`) |
| `uv sync`, `pip install -e .`, `pip install -r`, a script, a coverage run (pytest-cov, coverage.py) | The user clicks the row (or runs Coverage); a coverage run first asks the interpreter whether pytest-cov or coverage is there |
| Memory, Disassembly, data breakpoints | Not in a Python-only folder (debugpy is no native debugger) |

**The quiet test** as scenes (2026-12-20, lane `py-quiet`): `tools/fleet-probe/quiet.py` on
the 51 scenes with WEEP steps but the seven `web-*` ones (they need fixtures of their own), this
branch's release build (`python-close` with rung 5 and the Windows pass, `b7b6b4d`) against
`a66dd73`, the commit before the pack was merged, each built from source in its own target
folder; displays 301 to 306 and 321 to 326; scratch `HOME`, `XDG_*`, `CARGO_HOME`, uv and npm
caches; WEEP under `strace -f -e trace=execve`; on `PATH` in both runs basedpyright 1.39.3,
Pyright 1.1.411, Ruff 0.15.14, uv 0.11.21, gdb 17.2 and Python 3.13.18 holding pytest,
pytest-cov, coverage and debugpy (inside `shell.nix`, a `nix-shell` of these with `strace` and
Pillow). No Fleet shots were left on the machine, so the two builds were compared with each
other, as C and C++'s pass did.

| What | Result |
|---|---|
| Shots | 368 a build, all played (the driver's exit 0 in every scene); 334 the same to the pixel |
| Programs | the same set from both, scene by scene: `git`, `cargo` (and `.cargo-wrapped`), `rustc`, `rust-analyzer` and its proc-macro server, the terminal scenes' `bash`, `sh` (`sh -c exit 3`), `ps`, `clear`, `dircolors`, `seq`, `less`. No `python`, `basedpyright-langserver`, `pyright-langserver`, `ruff`, `uv`, `pip`, `gdb` or debugpy; their folders show in the trace only as `PATH`'s missed lookups of `git` and `cargo` |

The 34 shots that differ, each accounted for:

- **The Python pack in the Plugins tab** (`pack-index` `plugins`, `search`, `after`): "Bundled 10"
  (or "Results 10") with the row "Python 0.1.0 · python" after "Vue, Svelte and Astro". The tab
  lists every bundled pack whatever the workspace holds, as it lists C and C++ and the web packs
  on this Rust fixture; nothing of the pack runs for it.
- **The harness' noise**: the terminal's prompt naming each build's fixture folder (`b0-30x`
  against `b1-32x`; 21 shots of `terminal`, `terminal2`, `terminal-linux`, `terminal-scroll`,
  in `terminal` `long` and its scrolled shots also the order in which `sh` printed its two "not
  found" lines) and the tab's tooltip (`tabs` `tooltip`); the attach list's process ids (`debug`
  `attach`); the caret's blink (176 px: `debug` `ended`, `panels` `left-hidden` and `left-min`,
  `smart` `parameter-info`, `surface` `fold-hover`); the moment `cargo check` and rust-analyzer
  answered (`gutter` `digits4`: "checking probe-fixture (bin)" against "checking…"; `splits`
  `typed-right`: the two errors and the code vision row not yet in the newer build's shot; `run`
  `broken-rs`: `Cargo.lock`, which the scenes' `cargo check` writes, in the tree in one shot).

Found and fixed on the way, in the harness: `quiet.py` counted an `execve` that `strace -f`
split round another thread's call (`<unfinished ...>`, then `<... execve resumed> = -1 ENOENT`)
as a program started, so a missed `PATH` lookup of a hidden or absent program showed as run.
That is where the earlier passes' "`rustup` in one build's scene and not the other's at random"
came from (no `rustup` is on this machine's `PATH`), and here a `cargo` in `confirm-check`,
whose scene hides cargo. Read with both halves joined (`quiet.py --self-test` holds it), the two
builds start the same programs in every one of the 51 scenes, `rustup` in none.

**Rung 5's case by hand**: the Fleet fixture with a `pyproject.toml` (two dependencies and an
extra) and a `requirements.txt` (two lines) added and no `.py` file, `weep.pypi.registryLookups`
on in the user's settings, played as a scene (`pyproject.toml` opened, completion asked in its
dependencies, `requirements.txt` opened, "Python" searched in Tools and Actions, "Coverage" in
Actions, the Tools list; 8 shots) under `strace -f -e trace=execve,connect`, on this branch, on
`a66dd73`, and on this branch with a `main.py` added as the control (displays 341 to 343). This
branch's 8 shots are the same to the pixel as `a66dd73`'s: no hint or completion in either
manifest, "Nothing found" for Python in Tools, no Coverage. Both start only `git`, `cargo
metadata` and `rustc -vV`, connect to nothing outside the machine, and write no `pypi/` cache.
With `main.py` the same scene shows the help (`requests>=2.0` : 2.34.2, `pytest` : 9.0.3, the
completion, the requirement's "is available: 2.34.2" finding, "Cargo and Python" in Tools),
runs the interpreter's probe (`python3 -I -c`) and asks pypi.org (HTTPS to its addresses), so
the scene sees the help where a Python file is present. With `pack.rs`'
`nothing_of_python_waits_without_a_python_file` and `weep-lang`'s tests, this is rule 4,
measured.

## The network

Nothing of the pack reaches the network by itself. The manifest help asks PyPI only while the user's own `weep.pypi.registryLookups` is on, and never for a project that names another index (rung 5, "The network"). The installs on a click do (npm's registry
for basedpyright, PyPI through uv for Ruff; the project's install and a requirements file's,
rung 5), as the web servers' do; uv is told to download no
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

Rung 5's first half, 2026-12-20 (`lane/py-build`), the release build under `xprobe.py` (displays
281 and 282, scale 2, scratch config and home) on a fixture `pycalc` (`pyproject.toml` with a
script, a GUI script, two extras, two dependency groups and `[tool.pytest.ini_options]`
`pythonpath = ["src"]`; `requirements-dev.txt`; `src/calc/core.py`; `tests/test_core.py`; no
`.venv`), with Python 3.13 holding pytest, pytest-cov and coverage, basedpyright and Ruff on
`PATH`:

| Surface | Fleet skin | tui skin |
|---|---|---|
| "Jump to Python Tool" in Goto's Actions; the tool's tab named "Python" | Seen | Seen |
| The tree: `calc 0.3.0`, the two scripts with their entries ("(GUI)"), "Install pip install -e .", "requirements-dev.txt 2 packages", the two group rows "0 of 2" | Seen | Seen (run and debug marks on the scripts, run marks on the installs) |
| A group unfolded with its check boxes (`dev`, `docs`, off: no uv) | Seen | Seen (`[ ]`) |
| "Run with Coverage": the table "7/9 77.8%", "the project's tests, through pytest --cov", only the project's files; the gutter's stripes on `core.py` (the `if` partial, `return -1` and `unused`'s body red) | Seen | Seen |
| A check box clicked, a preset, Install run, a script run or debugged, a uv project, a requirements-only folder, a missing pytest-cov's words | Tested, not seen | Not seen |

The first coverage run on screen listed hundreds of the Nix Python's own library files (bare
`--cov`); fixed the same day (rung 3, Coverage). pytest leaves `.pytest_cache` and
`__pycache__` in the project, as the user's own run does.

Found there: the fixture's first `.venv` broke while WEEP ran (the Nix store collected the
interpreter it linked to), and a test run said "Could not start: No such file or directory"
for the environment discovery had found when the workspace opened; discovery is not run again
on its own. Made anew the environment ran. Seen and not the pack's: the Debug tool's process
row shows the Rust monogram for every launched session (`debug_tool.rs`' `session_icon`, an
estimate since M8, the web pack's sessions too); the interpreters' rows in "Toolchains" are
told apart only by their paths.

## Left

- Rung 5's manifest help: what is left is listed in its part (above).
- The project: run icons on `[project.scripts]` in `pyproject.toml`'s text (`BuildTool::places`;
  none now), Poetry's, PDM's and Hatch's own tables and their installers, the tree read again
  after an install ends (Refresh does it; an entry point's launch looks for the console script
  at the click, so a new install is used without it), a member's install in a pip project.
  `buildChoices` is one value a workspace, so a workspace with a Rust and a Python project keeps
  only the last build tool's choices between runs (cargo's fall back to its settings keys).
- Coverage: `python.extraPaths` on its `PYTHONPATH`; `uv run`'s environment where none is
  chosen; Windows (an entry point's `.exe` launcher run as a zip by the interpreter is untried).
- Fleet's Python REPL (`python/console/*`), `python.useCommonExtraPaths`,
  `python.terminal.activateVirtualEnv`, `conda.executable`, `pipenv.executable`,
  `poetry.executable` (Poetry's and pipenv's environments are not found).
- debugpy into WEEP's own folder on a click (it needs pip and the network and has no pinned
  release to check); a row for attaching to a listening debuggee; `pathMappings`.
- The type checker's `python.analysis.extraPaths` from Fleet's `python.extraPaths` (only runs
  get it now).
- Windows and macOS: nothing of the pack run there (the layouts `Scripts`, `Lib/site-packages`
  and `.exe` are in the code). For Windows it compiles, and its gpui-free tests pass under
  Wine (2026-12-20, from Linux; the real interpreter's, pytest's and debugpy's skip there);
  `docs/platform-checks.md`, "Python", lists what to look at.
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
