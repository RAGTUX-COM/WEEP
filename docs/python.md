# Python: the pack

Built on 2026-12-13 on the branch `lane/python`, in four lanes at once (the grammar, the
interpreter, the runs and tests, debugpy) and the language server's rung and the app's wiring
beside them. This is the record of the Python pack (`docs/roadmap.md`, "The packs", entry 5):
the decisions, each rung's status, what makes the tools show, what was seen, what is left and
what is out. Keep it current: a rung that gains or drops something says so in its section.

**Where the pack stands (2026-12-22).** Every rung of the roadmap's entry is built on Linux and
the pack is closed: the last list of what was left (Poetry's, pipenv's, PDM's and Hatch's
environments and projects, the program keys, the terminal's environment, the import paths into
the servers, Fleet's Python console, the attach row, debugpy into WEEP's folder on a click) was
built on 2026-12-22 in three lanes at once (`py-env`, `py-proj`, `py-repl`, each with its own
part below) and joined in a fourth (`py-int`: "2026-12-22: the three passes joined"). What
remains is Windows and macOS, run nowhere yet, and the small leftovers under "Left".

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
  `python/console/jump-to-tool` (Fleet's REPL, built 2026-12-22: "The console") and
  `run/run-anything/manage.py` (Django's, out). Fleet's `flask`, `fastapi` and `django` types are the frameworks' (out).
- **Fleet itself**, run headless under `xprobe.py` (display 243) on a Python file with Smart
  Mode off, for the colours (`docs/fleet-probe.md`, "Python: the colours of a file").
- **The tools, each run here** through `nix-shell`: Python 3.13.18 (and 3.12.16), basedpyright
  1.39.3 (on Pyright 1.1.409), Pyright 1.1.411, Ruff 0.15.14, uv 0.11.21, pytest 9.0.3,
  coverage 7.14.1, debugpy 1.8.20, gdb 17.2; on 2026-12-22 also Poetry 2.4.1, PDM 2.27.0,
  Hatch 1.16.5 and debugpy 1.8.23 (fetched by the install on a click). Every claim below about a tool was checked by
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
   names or `discover`. Fleet's `python.extraPaths` goes on `PYTHONPATH` for both, for their
   debugging and for Coverage, and into the type checker's and Ruff's settings (rung 2,
   "Environments and paths").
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
   environment, and (since 2026-12-22) with a link that installs it into WEEP's own folder. `justMyCode` is `weep.debugger.skipDependenciesInStepping` (off by default,
   as for Rust and JavaScript); the debuggee gets `PYTHONUNBUFFERED=1` unless the row sets it.
10. **Enter after a block's head** goes one level in, after `return`, `pass`, `raise`, `break`,
    `continue` one level out (`weep_syntax::indent`, given to the editor through
    `weep_text::Cursor::newline_stepped`; an estimate, Fleet's unprobed).

## Rungs

| Rung | What | Library (no gpui) | App side | State |
|---|---|---|---|---|
| 0 Text | Highlighting on Fleet's keys, folds, brackets, symbols and outline, inheritance marks, `complete-statement`, the indent after `:`, comment marks, the icon, snippets | `weep-syntax` (`python.rs`, `indent.rs`), `weep-text` (`LineStep`) | `assets.rs`, `skin.rs`, `list_popup.rs`, `editor.rs` (Enter) | Built; colours measured against Fleet |
| 1 Smart | basedpyright or Pyright and Ruff on one file, under the interpreter | `weep-lang` (rows), `weep-lsp` (`servers.rs`' toolchain rows with an install, uv; `client.rs`' dotted own section; `python.rs` against the real servers) | none (`workspace/smart.rs` takes the rows) | Built and tested against the real servers |
| 2 Run | The interpreter as the toolchain, `python` rows, the main guard's icon; Poetry's, pipenv's, PDM's, Hatch's and uv workspaces' environments, the program keys, the terminal's environment, the import paths into the servers, discovery run again (2026-12-22); the console (Fleet's Python REPL, 2026-12-22) | `weep-toolchain` (`python/`, `python/managers.rs`), `weep-run` (`python.rs`), `weep-settings` (`python.interpreters`, `python.extraPaths`), `weep-lang` and `weep-lsp` (`import_paths`, `restart_on_settings`), `weep-repl` | `workspace/runs.rs` (`PYTHONPATH`), `workspace/toolchains.rs`, `workspace/terminals.rs`, `repl_tool.rs`, `workspace/repl.rs` | Built; the environments tested against the real Poetry, pipenv and Hatch, the console against the real Python |
| 3 Test | pytest and unittest in the Tests tool, the gutter's test icons | `weep-run` (`testing/python.rs`, `testing/python/`) | none (the seam's) | Built and tested against the real pytest and unittest; coverage through rung 5's build tool |
| 4 Debug | debugpy: a file, a module, a test, children, attach; `weep.python-attach` with `pathMappings`, debugpy into WEEP's folder on a click (2026-12-22) | `weep-dap` (`python.rs`, `install.rs`' `PackageInstall`, `tree.rs`' children over TCP) | `py_debug.rs`, `pack.rs` (`debug_start`, adapters found under the root, `link_only_adapter`, `adapter_package_install`), `workspace/debug.rs`, `breakpoints.rs` (filters per adapter), `debug_tool.rs` (the session's icon) | Built and tested against the real debugpy |
| 5 Build | The project in the build tool's tool, Coverage; `pyproject.toml`, `requirements.txt` help; Poetry's, PDM's and Hatch's tables and installers, run icons in `pyproject.toml`, the tree read again after an install, PEP 508 markers in the help (2026-12-22) | `weep-pyproject` (`project`, `cover`, `manifest`, `spec`, `installed`, `registry`, `help`), `weep-lang` (`manifest_alone`), `weep-crates` (`toml` public), `weep-toolchain` (`python::site_packages`) | `pack.rs` (`build_tool_named`, `build_tools_among`, `Present::reads_manifest`, the help by its name, the lookups row), `workspace/manifest.rs` and `workspace/cargo.rs` (help and places wait for presence), `settings_schema.rs` | Built; the project and Coverage tested against the real pytest, pytest-cov and coverage, the help against a local index |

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
the main guard's icon: decision 6 and 8. `.tool-versions` is not read as a pin. Poetry's,
pipenv's, PDM's and Hatch's environments, the terminal, the import paths and discovery run
again: the next part.

#### Environments and paths (2026-12-22, `lane/py-env`)

Built beside two other lanes on the pack (`py-repl`, `py-proj`); this one is the Python kind
of `weep-toolchain`, the settings that feed it and what each Python process and server is
given. The tools, each run here: Poetry 2.4.1, pipenv 2026.5.1, Hatch 1.16.5, basedpyright
1.39.3, Ruff 0.15.14, Python 3.13.18, pytest, pytest-cov and coverage from nixpkgs.

1. **A project tool's environment** (`weep_toolchain::python::managers`). Only for a project
   with the tool's marker file (the workspace's root, and each folder one down, as for the
   in-project environments): Poetry's `poetry.lock` or `[tool.poetry]`, pipenv's `Pipfile`,
   PDM's `.pdm-python`, Hatch's `hatch.toml` or `[tool.hatch]`. **From files** (discovery,
   no process): Poetry's environments are `<name>-<hash>-py<X.Y>` in its `virtualenvs` folder
   (`POETRY_VIRTUALENVS_PATH`, else `virtualenvs.path` of the project's `poetry.toml` or the
   user's `config.toml`, else `<cache-dir>/virtualenvs`), the one `envs.toml` names first;
   pipenv's is `<name>-<hash>` in `WORKON_HOME` (else the XDG data folder's `virtualenvs`), or
   what a `.venv` file in the project names (`PIPENV_CUSTOM_VENV_NAME` too); PDM's is the one
   its `.pdm-python` names. Only the hash is matched (Poetry: the first eight characters of the
   URL-safe base64 of the SHA-256 of the project's resolved folder; pipenv: of the first six
   bytes of its `Pipfile`'s path's), never the name part, whose normalisation the tools change
   between releases; both were checked against the folders the real tools made. **From the
   tools** (the probe, which starts them, with a 15 s timeout, an estimate): `poetry env info
   --path`, `pipenv --venv`, `hatch env find default`, each in the project's folder without
   `VIRTUAL_ENV` and `CONDA_PREFIX` (both tools answer with the environment WEEP runs in when
   set); an answer is taken only when it is a folder that is there (Hatch names its folder
   whether it exists or not). None of the three makes an environment (tested: a project with
   the marker and no environment answers nothing and no folder appears; pipenv itself makes
   an empty `WORKON_HOME` folder). Hatch is asked, never read from files: its folder's hash
   was not worth a reader for one tool's default. An in-project `.venv` of such a project
   says the tool in its row (`Poetry`, `pipenv`, `PDM`), uv's own says `uv`.
2. **Which one is detected**: the workspace's in-project environment first (Poetry and uv
   take it first too), then the root project's tool environment (Poetry's active one first),
   then the one project one folder down that has any environment. Its reason is the tool
   (`Poetry`). The probe's answers join the list and keep the one row for a folder found
   both ways.
3. **Fleet's program keys**: `poetry.executable`, `pipenv.executable` and `conda.executable`
   are read from the user's own settings only (a cloned repository's settings name no program
   WEEP runs: the owner's rule for `program_key`), handed to the kind (`Kind::program_keys`,
   `weep_toolchain::set_programs`); without one the program is the first on `PATH` that is no
   shim. A change finds the toolchains again. `conda.executable` names conda's install as
   `CONDA_EXE` does (its folder's parent, a link followed when its own folder is no install),
   first among the installs.
4. **A uv workspace's environment** ("`uv run`'s environment where none is chosen"): a
   workspace whose root is a member of a uv workspace above it (`[tool.uv.workspace]
   members`, less `exclude`, matched a component at a time) finds that workspace's `.venv`
   (or its `UV_PROJECT_ENVIRONMENT`), source "uv workspace", and with nothing chosen it is
   applied, so runs, tests and Coverage run where `uv run` would. Where no environment exists
   at all `uv run` would make one (and may download); WEEP makes none and runs the detected
   interpreter.
5. **The terminal** (Fleet's `python.terminal.activateVirtualEnv`, on by default: Fleet's
   Settings page shows it checked, `docs/fleet-probe.md`): a new terminal of a workspace whose
   applied toolchain is an environment starts with `VIRTUAL_ENV` (`CONDA_PREFIX` for a conda
   one) set and its `bin` first on `PATH`, then `node_modules/.bin` before it where the web
   pack adds that. **The plain form, not `source activate`**: WEEP's terminal starts any shell
   (bash, zsh, fish, sh, nushell, PowerShell, cmd), each with its own activation script or none
   (a conda environment's needs `conda` itself); a typed `source` line shows in the terminal and
   its history and races the shell's start-up; the variables are what every other Python
   process WEEP starts gets, so the terminal runs what a run runs. What the plain form does not
   do: the prompt's `(name)` (a prompt that reads `VIRTUAL_ENV`, Starship's, shows it), the
   `deactivate` function, conda's `activate.d` scripts; a shell rc file that sets `PATH` anew
   puts its own first. Generic: the kind's `terminal_key` and `weep_toolchain::terminal_env`;
   an interpreter that is no environment (pyenv's, the system's) changes nothing.
6. **The import paths**: Fleet's `python.extraPaths` (and, while `python.useCommonExtraPaths`
   is not off, the workspace's `src` and `tests` where they exist; Fleet's default for the
   key was not seen, true is an estimate) go into the type checker's settings as
   `basedpyright.analysis.extraPaths` and `python.analysis.extraPaths` (Pyright's), absolute,
   after the user's own entries. A change reaches the running checker (`didChangeConfiguration`,
   then it asks again). Ruff has the notion as `src` (where first-party imports are looked
   for, which import sorting reads): Fleet's paths go into its inline `configuration.src`
   after Ruff's own defaults `.` and `src`, only where the key names a folder (Ruff's editor
   settings come before a project's `ruff.toml`), left alone where `weep.ruff.configuration`
   names a file. On the way: **Ruff never asks for settings** (no `workspace/configuration`)
   and passes over `didChangeConfiguration` (both tried), so `weep.ruff.*` never reached it;
   its row now sends them as `initializationOptions.settings` (Ruff's form: tried, the flat form
   is ignored) and a change restarts it (`restart_on_settings`). The seam is data:
   `import_paths` and `restart_on_settings` in the row.
7. **Coverage's environment**: the coverage run gets Fleet's `python.extraPaths` on
   `PYTHONPATH` as a run does (the app hands the folders in per workspace,
   `weep_toolchain::set_run_paths`, the kind's `run_paths_key`; `cover.rs` reads them where it
   resolves the row's command, its only change), and the uv workspace's environment of 4.
8. **Discovery again**: the "Toolchains" selector finds the toolchains again each time it
   opens (files; the versions known kept; a probe of an older discovery is dropped), and a run,
   a test run, a debug session or a coverage run whose applied toolchain went from the disk
   (its program gone, or a link to a gone interpreter) finds them again first, once, applies
   what that gives (the servers restarted when it changed) and says so in a notification,
   "The Python interpreter is gone": the program, and the one used now with its tag and reason,
   or that none is used and how to choose. The start goes on with the new one.
9. **A row's tag**: each interpreter's row reads "Python 3.13.18 (Poetry)", the tag after the
   version: `venv`, `uv` (a venv uv made, its `pyvenv.cfg` says), `Poetry`, `pipenv`, `PDM`,
   `Hatch`, `conda` / `conda: <name>`, `pyenv <name>`, `uv managed`, `asdf <name>`, `mise
   <name>`, `system` (an interpreter on `PATH`). The common row takes it as data
   (`Toolchain::tag`; Rust's, Node's and .NET's rows have none and read as before).

Tested: `weep-toolchain` (the hashes against the tools' folders, markers, Poetry's
`envs.toml`, pipenv's `.venv` file, PDM, the uv workspace's members, every tag,
`conda.executable`, the terminal's variables, a gone link; and
`poetry_pipenv_and_hatch_asked_for_their_environments` against the real three, each making
an environment offline into the test's own folders), `weep-lsp` (`fleets_extra_paths_reach_
the_checker`: basedpyright's unresolved import gone after the setting changes while it runs,
and at its start; `ruff_takes_its_settings_at_the_start_and_extra_paths_as_src`: Ruff's
organise-imports edit with and without), `weep-pyproject` (`extra_paths_reach_a_coverage_run`
under the real pytest-cov), the app's words (`a_rows_tag_follows_its_version`,
`a_gone_toolchain_is_said_with_what_replaces_it`).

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
`python.extraPaths` is on a coverage run's `PYTHONPATH` too (2026-12-22, rung 2's
"Environments and paths").

### Rung 4: debugging

Decision 9. A `python` row launches its file or module, a `python-tests` row its framework's
module with its targets (read as its run reads them), a gutter icon's test its one test. Child
processes (`subprocess`, `multiprocessing`) are child sessions of the one session, as
js-debug's are: debugpy names the address in a `startDebugging` request (it sends its own
`debugpyAttach` only to a client that lacks that capability), and the tree connects there.
Exception breakpoints are debugpy's own filters (`raised`, `uncaught`, `userUnhandled`), each
debugpy's own since 2026-12-22 (a filter's state belongs to the adapter that offered it, so
js-debug's `uncaught` and debugpy's are two).
Attach by process id goes through gdb (on `PATH`, with ptrace allowed: Linux's Yama lets only
a parent trace unless the program allows it); a Python process is offered to debugpy in the
attach dialog when Python is present. Attaching to a debuggee that listens (`python -m debugpy
--listen`) is WEEP's own run.json type `weep.python-attach` since 2026-12-22 (Fleet has none;
the 2026-12-22 pass below).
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
error with its line. Poetry's, PDM's and Hatch's own tables are read since 2026-12-22 (the
pass below). Coverage is under rung 3.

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

Built since (2026-12-22): a hint for a requirement whose marker leaves the interpreter out (the
pass below). What was left needed a decision rather than code, and the owner decided on
2026-12-22 to leave each of the five as it is (out, for the reason given): the files beside
`requirements.txt` the row may not list (`requirements-dev.txt`, pip-tools' `.in`) wait on the
row's `manifests` taking more than whole names (globs in the language table, a format change);
Poetry's constraint language (`^1.2`, `~1.2`, tables) is a second grammar beside PEP 440 that
the help would have to own; uv's own cache (`rkyv`, a format uv does not keep stable) and pip's
HTTP cache are not read; `requires-python` of a release against the project's (the simple API
gives it per file, which the cache drops) changes what is cached; a release's summary in
completion is in Warehouse's JSON API, not the simple API, so a second request per name. The real
PyPI was asked in the quiet test's control (2026-12-20, "Rung 5's case by hand": `requests`
2.34.2 shown), never by a test.

### 2026-12-22: the project's tools, the debugger's leftovers (`lane/py-proj`)

Built beside two other lanes on the same pack (`py-repl`, Fleet's console; `py-env`, the
toolchain's Poetry, pipenv and conda environments, `python.extraPaths`, the terminal's
activation). This lane's ground: `weep-pyproject`, the common build tool, the manifest help, the
debugpy side of `weep-dap`, and three things of the common debugger.

**Poetry's, PDM's and Hatch's tables** (`project.rs`). Who installs is chosen by the lock file
first (`uv.lock`, `poetry.lock`, `pdm.lock`), then the tool's own table (`[tool.uv]`,
`[tool.poetry]`, PDM's `dev-dependencies` or `scripts`, a `hatch.toml`, `[tool.hatch.envs]`),
else pip; a build backend's table alone (`[tool.hatch.build]`, `[tool.pdm.build]`) is pip's
(pip builds through the backend). Read into the tree:

- Poetry: `[tool.poetry] name` and `version` where `[project]` has none, its entry points
  (`scripts`, the string form and Poetry 2's `{reference, type = "console"}`; a `file` script
  is no entry point), `extras`, its groups (`group.<name>.dependencies`, the old
  `dev-dependencies` as `dev`) with `optional = true` read: a group not optional starts on, as
  Poetry installs it. The install's line: `poetry install`, `--with=<optional groups chosen>`,
  `--without=<other groups not chosen>`, `-E <extra>` each.
- PDM: the old `[tool.pdm.dev-dependencies]` as groups, every dev group on (PDM's default);
  `[tool.pdm.scripts]` (a string, a list, a table's `cmd`, `shell`, `call` or `composite`; `_`
  is the shared options, no script) as rows run by `pdm run <name>`. The install's line: `pdm
  install`, `-G <extra>` each, `--without=<dev groups not chosen>`.
- Hatch: each environment of `[tool.hatch.envs]` (or a `hatch.toml`'s `[envs]`, which Hatch
  reads alone when there is one), `default` first, as a row noted with its dependency count and
  its `features`, whose Run is `hatch env create <env>`, with its scripts under it (`hatch run
  <script>` in the default environment, `hatch run <env>:<script>` in another). The install's
  line is `hatch env create`. No check boxes or presets: Hatch installs what an environment's
  own table says, and its command line takes no extras.
- The package row's tooltip says how many dependencies it has (`[project] dependencies`, else
  Poetry's less `python`).

Every line was run against the real tools (`tests/installers.rs`, Poetry 2.4.1, PDM 2.27.0,
Hatch 1.16.5, `nix-shell -p poetry pdm hatch`, scratch homes; Poetry's and PDM's installs with
`--dry-run`, Hatch's environments `skip-install`; nothing fetched): Poetry takes the line and
refuses a group it does not have (so the names are Poetry's), PDM takes it, Hatch creates both
environments and runs both scripts. PDM does not check `--without`'s names, so that its groups
are left out was not seen with a package to leave out (no network for one). Every install row
still runs only on the click.

**Run icons in `pyproject.toml`** (`project::places`, `BuildTool::places`, as `package.json`'s
scripts): on the name of each entry of `[project.scripts]`, `[project.gui-scripts]` and
`[tool.poetry.scripts]` (Run and Debug, the tree's own row: the environment's console script,
else the entry point through `python -c`, else `python -m` for a module alone), and of
`[tool.pdm.scripts]` and a Hatch environment's `scripts` (Run). Read from the editor's text with
`weep_crates::toml`'s tolerant reader: a dotted key (`scripts.cli = ...`) and an inline table
(`gui-scripts = { ... }`) count, a string still open gives no icon. The console script is looked
up when the text is read (open, each edit, save), the tree's at the click.

**The tree read again after an install** (`Project::reads_again_after`, common, no language
named): a build tool says which of its actions leave something its tree reads; the app keeps
the names of the rows they started and reads the projects again when one's run ends (rerun from
its tab too). Python's: Install, a requirements file's install, a Hatch environment's creation.

**A member's install in a pip project.** A folder of several pip projects (a `pyproject.toml`
at the root and others below it, no uv workspace) reads each as a project of its own, none
covering another, and each one's Install is `pip install -e .[extras]` in its own folder under
the workspace's interpreter: it was so already and is now tested
(`each_pip_project_of_a_workspace_installs_itself`). Nesting them under the root as uv's members
are would need a declaration of membership that pip has not; none was invented.

**`buildChoices` per build tool** (`layout.rs`, common): the choices are kept under
`buildChoicesByTool.<build tool's id>`, written by each build tool's first project. The single
`buildChoices` (and the older `cargoFeatures`) is left as it was and read by a build tool that
has no value of its own yet, whose `Project::choices` takes from it only what it can read (cargo
its features, Python its `pyproject` key), so nobody's saved state is lost. Tested
(`each_build_tool_keeps_its_own_choices`: cargo's, npm's and Python's beside each other, carried
through a layout written again, an entry with the oldest name).

**Manifest help: a requirement whose marker leaves the interpreter out** (`spec::marker_holds`,
`installed::interpreter_version`). PEP 508 markers are evaluated, three-valued, against what
files say: `python_version` and `python_full_version` from the environment's `pyvenv.cfg`
(`version` or `version_info`), else its `lib/pythonX.Y`; `sys_platform`, `platform_system`,
`os_name` from the build; `extra`, `implementation_name`, `platform_machine` and the like are
unknown, and a marker they decide says nothing. One that is false gets "not for Python 3.13:
its marker" in its hint, and no installed or locked version is held against it. Since 2026-12-24
the words name the part that left it out ("not for Linux: its marker" for a platform's;
`spec::marker_left_out`, below).

**Coverage.** Nothing built: its leftovers are `py-env`'s (`python.extraPaths`, `uv run`'s
environment) but Windows' entry point launcher (an `.exe` with the script zipped in, which the
interpreter runs as a zip), which stays untried: no Windows machine was used.

**debugpy's leftovers** (`weep-dap/src/python.rs`, `py_debug.rs`):

- **Attaching to a debuggee that listens**: WEEP's own run.json type `weep.python-attach`
  (Fleet 1.48 has no Python attach type; `nodeAttach`'s `pid` and `kind` are Node's). Its fields
  are VS Code's for the same request: `host` (default `127.0.0.1`), `port`, `pathMappings`
  (`[{"localRoot", "remoteRoot"}]`, a relative `localRoot` taken from the workspace's root with
  `.` dropped, Fleet's variables expanded). It is debugpy's `attach` with `connect`; the
  debuggee's own adapter is spoken to, so no debugpy is needed in the workspace's interpreter
  (`link_only`). Run says WEEP cannot run it, as for `nodeAttach`. Tested against the real
  debugpy: a debuggee started in another folder, a breakpoint set in the workspace's copy, the
  stop shown at the workspace's file (`a_listening_debuggee_elsewhere_is_mapped_to_the_workspace`).
- **debugpy into WEEP's folder on a click**: where the workspace's interpreter has none, the
  "No debug adapter found" notification adds "Or install it into WEEP's own folder (<folder>):
  <line>" and the link "Install into WEEP's folder" (the web adapters'). The line is `uv pip
  install --no-python-downloads --python <interpreter> --target <config>/adapters/debugpy
  debugpy` where uv is on `PATH`, else `<interpreter> -m pip install
  --disable-pip-version-check --no-input --target ... debugpy`, run in that folder. What is
  fetched: debugpy's newest release from the index the user's uv or pip is set to (PyPI by
  default), one wheel for that interpreter, no dependency (1.8.23, 3.8 MiB, on 2026-12-22). It
  runs once; WEEP never updates it (a debugpy there is used as it is). It fits the seam the
  servers use (a package manager into WEEP's folder on a click) rather than js-debug's pinned
  archive: debugpy has no release archive to pin, its wheels are per interpreter. Tested: the
  install and a debug session under an interpreter with no debugpy
  (`debugpy_installed_into_weeps_folder_debugs`, only with `WEEP_TEST_DEBUGPY_INSTALL=1`, as it
  fetches; run once here with `nix-shell -p python3 uv`).
- **An exception filter belongs to its adapter** (`breakpoints.rs`, common): each entry keeps
  the adapter that offered it (`layout.json`'s `exceptionBreakpoints[].adapter`), a session sends
  its own adapter's and offers into its own. An older WEEP's entry without one stands for every
  adapter's filter of its id until that adapter first offers it, which then takes its state.
  debugpy's `uncaught` (on by default) is no longer turned off by a JavaScript session, whose
  js-debug `uncaught` is off by default. Tested as plain functions (`a_filter_belongs_to_its_adapter`,
  `an_older_saved_filter_stands_for_every_adapters`). The Breakpoints tool's exception group is
  hidden (`SHOW_BREAKPOINT_EXTRAS`, off since the twenty-fourth pass), so the two rows (told
  apart by " (<adapter>)" where their labels are the same) were not seen.

**The quiet test for what could newly show or start** (2026-12-22): `quiet.py` on the ten
scenes that touch what changed (`run`, `debug`, `debug-rest`, `smart`, `editor`, `panels`,
`goto`, `gutter`, `leftovers`, `toast`: run icons, the debugger, the layout, the toasts), this
lane's release build against `bfc6518` (the branch's base, built from `git archive` in a scratch
folder), displays 342 to 344 and 346 to 348, `strace -f -e trace=execve`, scratch homes and
caches. Both builds start the same programs in every scene (`git`, `cargo` and
`.cargo-wrapped`, `rustc`, `rust-analyzer` and its proc-macro server, `ps`, `sh`); no
`python`, `uv`, `pip`, `poetry`, `pdm`, `hatch` or debugpy. 97 shots a build, 95 the same to the
pixel; the two others are timing (`debug` `actions-breakpoint`: rust-analyzer's semantic
colours and inlay hint arrived before the newer build's shot; `smart` `parameter-info`: the
caret's blink). make-fixture's first commit failed on the first fixture of each display in both
builds alike (its cause not found; those scenes ran on the fixture uncommitted, in both). And by
hand (above, "What was seen"): a `pyproject.toml` beside no Python file shows no run icon and no
Python tool.

**The Debug tool's process row icon** (`debug_tool.rs`' `session_icon`, common): a session
keeps its row's `"type"` (`DebugSession::kind`); its icon is the file icon of that type's
language (Rust's for `cargo`, Python's for `python`, JavaScript's for `node`), and the debug
icon for an attach or a type no language owns. In the tui skin the row shows its state's dot, no
icon. Since the joined tree (`all-int`, 2026-12-22) an attach that comes from a run.json row
(`weep.python-attach`, a .NET test's host) shows its row's language too; only the attach
dialog's sessions, which have no row, keep the debug icon.

## The console (Fleet's Python REPL)

Built on 2026-12-22 in the lane `py-repl`: the tool behind Fleet's `python/console/new-tool`
and `python/console/jump-to-tool`. Library `crates/weep-repl` (no gpui), app
`crates/weep/src/repl_tool.rs` (the view) and `workspace/repl.rs` (the actions, the tabs, the
editor's code sent).

**Fleet's own console, as far as it could be seen** (Fleet 1.48.261 under `xprobe.py`, display
320, `--trust`, offline, on a folder holding one `main.py`; `docs/fleet-probe.md`, "Python:
Fleet's REPL actions"). Actions lists the two ids as "Jump to Python REPL Tool" and "New Python
REPL Tool". Before the workspace had settled both were greyed and the list's selection
passed over them. Once Fleet had tried for its IntelliJ backend, "New Python REPL Tool" could
be chosen, with or without an editor open. "Jump to" stayed greyed: no console existed yet.
Choosing it showed nothing. Fleet's log says why: `PythonConsoleEntity: Couldn't find
PythonService for project root ... intellij`. Fleet's Python, its console included, runs in
the IntelliJ backend (`fleet-backend-252.16528`), which is not on this machine (403 from
plugins.jetbrains.com in the owner's own log, and no network in the sandbox). So what the
tool looks like, what it starts, its prompt, its history keys, its tab's name past "Python
REPL" and how a selection reaches it were **not seen**. Fleet 1.48 has no action id for sending
code to it (`actions.txt` has the two only) and no editor menu row for it (the editor's menu
on `main.py`: Quick Fixes, AI Actions, Refactor, Go To, Reformat Code, Git, Cut, Copy,
Paste, Plugins).

Decisions:

1. **WEEP's own console, not the interpreter's REPL in a terminal.** Fleet's console is
   PyCharm's (the backend's), and that console is an input field with its own history over an
   interpreter on pipes, not a terminal. Built that way, the console decides when an entry is
   whole, keeps the history, colours the input as Python and frames what the code writes. All
   of that can be tested without a screen, and it works alike for every interpreter and on every
   system. Python's own REPL in `weep-terminal` was passed over: 3.13's new REPL and the old
   one differ in keys, history and multi-line editing, a pyenv or conda interpreter may lack
   readline, and sending a selection into a terminal REPL breaks on blank lines inside a
   block (the REPL ends the block there).
2. **The process**: the bare `python` through `weep_toolchain::resolve` (the chosen
   interpreter, its environment's folder first on `PATH`, `VIRTUAL_ENV` set, as every Python
   process of the pack), `-u -c <driver>`, in the workspace's root, with `python.extraPaths`
   on `PYTHONPATH` before the inherited value, as a `python` row's run gets them. The
   driver (`crates/weep-repl/src/python/weep_console.py`, passed on the command line,
   nothing written to disk) runs each entry in `__main__`, as the interactive interpreter does:
   every statement, then the last one's value shown when it is an expression (and kept in
   `_`), tracebacks without the driver's frames, `input()` and `sys.stdin` asking the console
   for a line, `$PYTHONSTARTUP` run first, `sys.argv` `['']`, `''` first on `sys.path`.
   What the code writes to `sys.stdout` and `sys.stderr` comes back framed (`frame.rs`), so the
   two streams keep their order. Bytes written to the descriptors themselves (a C extension, a
   child process) are shown as they come. The process is in a group of its own.
3. **Multi-line entries**: Enter runs the entry unless it needs another line
   (`weep_repl::python::needs_more`). That is the interactive interpreter's rule, read from the
   text alone: a line inside brackets, a triple-quoted string or after a `\` goes on; an entry
   with a compound statement or a decorator goes on until a blank line. It is tested against
   `codeop.compile_command` on 43 entries. It differs on purpose in one place: a block followed
   by a line that is not indented still reads on, where the interpreter calls it an error,
   because the console runs the whole entry as a module, where that is valid. Shift+Enter
   always opens another line. The new line starts at the last line's indent, one level (four
   spaces) deeper after a `:`. The lines typed so far stand above the field, coloured.
4. **History**: Up and Down walk the entries run (a whole entry, several lines included), the
   text being typed coming back at the end of the walk; the same entry twice in a row is kept
   once; 1000 entries a console. Since 2026-12-24 it is kept between runs of WEEP, a file per
   language and workspace root (below, "2026-12-24"), unless `weep.console.keepHistory` is
   `false`. **What is typed while an entry runs is in no history**, neither Up's nor the
   file's (below, the same place).
5. **Ctrl+C** with nothing selected in the field sends SIGINT to the process group: the running
   entry ends in `KeyboardInterrupt`, and what it started (`subprocess`) is interrupted too.
   Between entries the driver ignores it, and Ctrl+C drops the lines being typed. **Restart**
   (the band's link, `weep/python/console/restart`) kills the group and starts a new
   interpreter in the same tab, saying "Restarted". **An exit** (`exit()`, `sys.exit(3)`, a
   crash) is said in the run tool's words, "Process finished with exit code 3". Enter after
   that starts a new process and runs the entry there.
6. **One or more consoles**: `python/console/new-tool` makes a new tab in the bottom panel
   (each its own process, all named "Python REPL"); `python/console/jump-to-tool` shows the
   focused or last used one, else makes one. The `+` chooser and Goto's Tools list "Python REPL"
   only where a Python file is (`pack::LANGUAGE_TOOLS`, beside `LANGUAGE_ACTIONS`).
7. **Sending code: `weep/python/console/send`**, WEEP's own (Fleet has no id), "Send to Python
   REPL" in the editor's menu of a Python file (before Fleet's rows) and in Actions. No chord in
   the bundled keymap. It sends the selection with its common indent taken off (a method's body
   runs at the top level), else the statement at the caret (`statement_at`: its logical line;
   from a block's head the whole block with its `elif`/`else`/`except` and a definition's
   decorators). It goes to the focused or last used console, else to a new one, and the editor
   keeps the focus. An entry sent while another runs waits its turn.
8. **The form** is the Debugger Console's, measured in Fleet (batch 13): an entry's block with
   its input after a chevron on a band of `background.secondary`, its output under it (the
   error stream in `text.dangerous`), the time and "rerun" at the right, a rule between blocks.
   The field sits on the band across the bottom, with "Restart" at its right. Over it all, the
   interpreter's version line and its path. In the tui skin: `›` and the code on the band's
   colour, output rows, `3ms  rerun` at the right, a rule holding Restart, the lines typed, the
   field. Every value past the Debugger Console's is an estimate (`docs/fleet-probe.md`,
   "Python: the console").

Not done: interrupting on Windows (no SIGINT for a process without a console; the console
says so and Restart remains), a variables view (PyCharm's), matplotlib's windows (the
interpreter's own, untried). Completion in the field, the history kept between runs, the
caret's move after a send and `python.extraPaths` on Restart came on 2026-12-24 (below).

## 2026-12-22: the three passes joined (`py-int`)

The three lanes' trees (`py-env`, `py-proj`, `py-repl`, all on `bfc6518`) were joined in one
(`lane/py-int`). Their code met in `workspace/debug.rs`, `workspace/runs.rs`,
`workspace/cargo.rs` and `packs/python/languages.toml` (`py-proj` and `py-env`),
`workspace/terminals.rs` (`py-repl` and `py-env`), `pack.rs` (`py-proj` and `py-repl`) and
`Cargo.lock`; each joined without a conflict, and each lane's reason holds beside the other's.
What only showed once they met, each fixed small:

- **The project tool's installers run the program the settings name.** `py-proj`'s rows
  started a bare `poetry`, `pdm` or `hatch`; `py-env` reads Fleet's `poetry.executable` (and
  `pipenv.executable`, `conda.executable`) from the user's own settings for discovery. A row
  now starts what `weep_toolchain::program` gives where the settings name one
  (`weep_pyproject::project::tool_program`, every install and task row), else the bare name,
  which the toolchain applied resolves: the environment `py-env` found is the row's
  `VIRTUAL_ENV` and first on its `PATH`, so `poetry install` installs into it. PDM and Hatch
  have no key of Fleet's; they go the same way by name. Tested
  (`a_tools_row_starts_the_program_the_settings_name`).
- **Every start looks for a gone interpreter.** `py-env`'s `toolchains_before_start` ran
  before a run, a test run, Coverage and `debug_config`; it now also runs before
  `launch_debug` (a run icon's or a project row's Debug, which never pass through
  `debug_config`), the attach to a process (debugpy by pid runs under the interpreter), and
  the console: a new console looks first, and a start inside its tab (Restart, Enter after an
  exit) whose applied toolchain is gone is held (`ReplEvent::ToolchainGone`) until the
  workspace has looked again, then started with what was found (`ReplView::start_now`). A
  `weep.python-attach` row needs no interpreter (`link_only`) and goes through
  `debug_config` anyway.
- **The console and the terminal agree.** Both read the toolchain applied for the root: the
  console through `weep_toolchain::resolve` (its `VIRTUAL_ENV` and `PATH`), a new terminal
  through `terminal_env` (the same variables, unless `python.terminal.activateVirtualEnv` is
  off). Seen: the same Poetry environment in both (below).
- **The gone interpreter's card shows its paths whole** (`Notification::whole`): the words end
  in the two interpreters' paths, which Fleet's three-line clamp cut in the Fleet skin. Only
  this notification is unclamped.
- **The console's field in the tui skin** draws its `›` itself in the two cells the entries'
  lines keep before their code, so the field's text stands in the code's column on an entry's
  first line too (it stood one cell left of it; the lines typed above were already right).
- **A marker written with TOML's escaped quotes** (`"tomli; python_version < \"3.11\""`, the
  form `pyproject.toml`s use most) was read with its backslashes and never held against the
  interpreter: the marker is now taken from the string's decoded value (the ranges still from
  its text). Tested (`a_markers_escaped_quotes_are_its_values`) and seen.

The Breakpoints tool's exception group stays hidden. `SHOW_BREAKPOINT_EXTRAS` was turned off
in the twenty-fourth pass (2026-11-05, macOS, `docs/fleet-probe.md`, "Twenty-fourth pass"):
Fleet 1.48's Breakpoints tool lists line breakpoints only and shows nothing for a selected row
(`rest7-fleet-bp-tool.png`), so the owner chose to hide WEEP's exception group and properties;
the code stays compiled and tested so they can come back. `py-proj`'s filters per adapter live
in the store and the protocol, and reach the session either way.

## 2026-12-24: the leftovers and the console (`py-left`)

A pass over "Left". The console's parts are common code: `repl_tool.rs` and `weep-repl`'s
`complete`, `history` and `next_statement` name no language, and F# Interactive got the
history and the caret's move with them.

**The console.**

- **Completion in the field.** Tab asks the running interpreter when the caret is at the
  field's end, nothing runs and the text ends in a dotted name that starts with a letter or
  `_` (`pri`, `os.pa`, `os.`; `weep_repl::complete::asks`). Anywhere else Tab indents, as
  before. After a call or an index (`f(a).`, `d[0].`) nothing is asked: the value would have
  to be computed, which the interpreter's own Tab does not do either. The request is a new
  frame to the driver (`t <length>\n<text>`), answered by the frame `c` (the word, then a name
  a line): the keywords, builtins and the live `__main__`'s names, or a value's attributes,
  private names left out until a `_` is typed, sorted, 500 at most. **No property is
  evaluated**: a dotted name is followed by a static look-up (`inspect.getattr_static`), which
  runs no property, no descriptor of the user's and no `__getattr__`; so after a property
  (`df.columns.`) no name is offered. A `__dir__` of the user's is still called. Ctrl+C ends a
  completion that hangs there with an empty answer, the namespace kept, and until it is
  answered the console counts as busy (not on Windows, where Restart remains). It is
  answered while `input()` waits too. One name goes into the field at once. Several are a list
  above the field, the text first taken as far as they all agree: typing narrows it, Up and
  Down choose, Enter or Tab takes the chosen name, Escape closes it. Eight rows show
  (`complete::ROWS`, an estimate). The form is the editor's completion popup's (its row height,
  radius and colours; no new size) in the Fleet skin, rows of cells over the rule in the tui
  skin. A console with no driver completes nothing (`Session::completes`: F# Interactive),
  and Tab indents there.
- **The history kept between runs**: a text file,
  `<WEEP's config folder>/console-history/<language's id>/<the root's last folder>-<hash>.txt`, the hash the first 16
  hexadecimal digits of the SHA-256 of the root's whole path and the folder's name flattened and
  cut to 64 bytes, so two roots never share a file and no path is too long for a name
  (`weep_repl::history::file`; the config folder, where the databases' `db-history/` lies: a
  cache may be emptied, a history is the user's). An entry a line (`\n` and `\\` escaped),
  appended as it is run, the last 1000 read when a console's tab is made; a file past 2000 lines
  is written again with its last 1000. An entry over 16 KiB is not kept (a file's worth of code
  sent from the editor), an answer to `input()` never (it may be a password). **The rule for what
  is typed: a text any of which was typed, or which was entered, while an entry runs or asks is
  never kept**, neither in the file nor for Up, whatever becomes of it (`history::Typed`). A
  password meant for a child process (`subprocess`, `getpass` on a terminal, F#'s
  `Console.ReadLine`) cannot be told from code typed ahead, and what the child does not read
  runs as a failing entry later. Code typed ahead is therefore not recalled either; code sent
  from the editor is, since it is a file's text. "rerun" of a block that was not kept does not
  keep it. The file is made
  with mode 0600 on Unix. WEEP's own setting `weep.console.keepHistory` (default `true`) turns
  it off: `false` in the user's own settings or in the workspace's reads and writes no file.
  The key has no Settings row (it works from `settings.json`): a choice for the owner.
- **A send moves the caret** to the next statement's first line when nothing was selected
  (`weep_repl::next_statement`: the first line after the statement sent that is not blank and
  not a comment; `Editor::move_caret_to_line_start`), so sending again and again walks the file.
  A selection's send leaves the caret and the selection alone.
- **`python.extraPaths` on Restart**: the console's environment is read at every start of its
  process (`ReplEnv`, a function, where it was a value), so Restart and the Enter after an exit
  see a change, not only a new tab.
- **A variables view: left out.** It does not fall out cheaply: the debugger's variable rows
  are bound to a DAP session's `variablesReference`s (`debug_tool.rs`), and the console has no
  such session. It would need a protocol of its own for children, paging and reprs, and a tool.
  `dir()` and completion on the live namespace are what there is.

**The marker hint's words.** `weep_pyproject::spec::marker_left_out` says which part of a
false marker left the requirement out (`MarkerPart::Python`: the `python_*` and
`implementation_*` variables; `Platform`: `sys_platform`, `os_name`, `platform_*`; through
`and`, `or` and brackets, only the sides that are false). The hint reads "not for Linux: its
marker" (`sys_platform == "win32"`), "not for Python 3.13: its marker" (`python_version <
"3.11"`), "not for Python 3.13 on Linux: its marker" (both).

**A Hatch matrix** is expanded into its environments, by Hatch's names
(`weep_pyproject::project::matrix_names`): the `python` (or `py`) variable first with `py` in
front, the other values through `matrix-name-format` (default `{value}`), joined with `-`,
`<env>.` in front unless the environment is `default`, the last variable fastest, each
`[[matrix]]` table in turn. A project shows 100 environments of its matrices at most
(`MATRIX_LIMIT`; the product is counted, not built), and the tool's note says how many
combinations are not shown. Each carries the table's dependencies and scripts. A script's run
icon in the text still runs `hatch run <env>:<script>`, which Hatch runs in every one.
Matrix `overrides` are not read (an environment's dependencies are the table's).

**Another project's environment** is no longer taken for the root's:
`weep_toolchain::python::managers::is_project` (a tool's marker, `setup.py`, `setup.cfg`,
`requirements.txt`, a lock file, or a `pyproject.toml` with a `[project]` table; one holding
tool configuration alone is none) keeps `detect` from looking one folder down when the root
is itself a project. A root that is no project (a folder of scripts over `api/.venv`) still
gets the one below.

**Coverage in a uv project with no environment**: said in words. With pytest-cov or coverage
missing, the message is "the uv project <root> has no environment yet: `uv sync` there makes
it (WEEP makes none unasked)"; when the run goes through another interpreter that has them,
the result's line ends "not in a uv environment (none yet: uv sync)" (`cover::
uv_project_without_environment`). WEEP runs no `uv run` or `uv sync` of its own.

**A member's install in a pip project** was already built (`py-proj`: every project of the
workspace has its own Install row; `each_pip_project_of_a_workspace_installs_itself`). The
line in "Left" was stale.

Tests, on Linux (NixOS), all with a scratch `HOME` and XDG folders: `weep-pyproject` 58 and its
`tests/installers.rs` 4 against Hatch 1.16.5, Poetry 2.4.1, PDM 2.27.0 and uv 0.11.21 under
Python 3.13.18 (`nix-shell -p 'python3.withPackages(ps: [ps.pytest ps.debugpy ps.pytest-cov
ps.coverage])' poetry pdm hatch uv basedpyright ruff pipenv`); the new one compares the tree's
environments with the real `hatch env show --json` offline, creates `test.py<version>-4.2` and
runs its script. `weep-toolchain` 100 there. `weep-repl` 46: completion against the real
`python3` (names of a module, of the live namespace, private names, a name made by an earlier
entry, while `input()` waits), the history file (kept, bounded, off), and F# Interactive against
the real `dotnet fsi` (.NET SDK 10.0.404, offline, a scratch `DOTNET_CLI_HOME`), which now also
checks that it is asked for no completion.

Seen (`xprobe.py`, displays 320 to 323, the release build, Python 3.13.18): in the Fleet skin
the list over the field for `os.pa`, narrowed by typing, a name taken; three sends walking
`import os`, `def add`, `total = add(1,` (two lines) to line 10; the history of an earlier run
on Up in a new WEEP (a two-line entry whole); after `python.extraPaths: ["vendor"]` was written
and Restart clicked, `import vendored_mod` found. In the tui skin the list as rows of cells
over the rule (a first draw let the transcript show through its rows: fixed, an opaque ground).
F# Interactive on a `.fsx` file: Tab indents, two sends moved the caret from `let add` over
`let total =` (three lines) to `printfn`, its history file written under
`console-history/fsharp/`, Restart. The marker hints and the matrix's four environments
(`test.py3.12-4.2` to `test.py3.13-5.0`) in `pyproject.toml` and the Python tool, both skins.
Not seen: the coverage words (a test's), the history off by the setting (a test's), the
tui skin's history and Restart (the same code as the Fleet skin's).

## 2026-12-24: files other programs change (`lane/csharp-watch`)

Neither Pyright nor Ruff's server watches files by itself, so a module another program wrote (a
terminal, a code generator, git) was not known until the server started again. Both register
watchers when offered `workspace/didChangeWatchedFiles`, and their rows now have
`watched_files`: WEEP tells them of what they name in the workspace (`docs/csharp.md`, "The files
roslyn-ls watches", has the way it is done and its cost). Against basedpyright 1.39.3 a missing import was
right 0.2 s after its module was created, a changed module's attribute at once; Ruff 0.15.14 read
a `pyproject.toml` again at once; without it neither was seen in 12 s. Seen in the app (Fleet's
skin) for all three. basedpyright kept a changed `[tool.basedpyright]` table of
`pyproject.toml` unread in one try (a rule turned on): not looked into. Not
followed: the interpreter's own library and an environment git ignores, so a package installed
from a terminal is seen as before, at the server's next start.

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
| `poetry env info --path`, `pipenv --venv`, `hatch env find default` (the probe's part) | As the probe, and only in a project folder (the root, one down) with the tool's marker file; never one that makes an environment |
| A new terminal's `VIRTUAL_ENV` and `PATH` | The user opens a terminal while an environment is applied (a Python file present) and `python.terminal.activateVirtualEnv` is not off |
| basedpyright or Pyright, Ruff | A Python file opened in an editor with Smart Mode on; a missing Ruff said once on the machine |
| Tests and `weep/tests/*` | A Python file present (its row has a runner) |
| Run icons on tests and the main guard | A Python file opened; the project's configuration files read when it opens or is saved, nothing started |
| pytest, unittest, the reporters written to the cache | The user runs a test row or icon |
| debugpy, gdb | The user debugs a row or attaches to a Python process |
| The build tool's tool (named "Python") and Coverage; `pyproject.toml` and `requirements.txt` read as projects (at the root and below), their help | A Python file is in the index; a manifest alone shows nothing (`manifest_alone = false`) |
| `uv sync`, `pip install -e .`, `pip install -r`, a script, a coverage run (pytest-cov, coverage.py) | The user clicks the row (or runs Coverage); a coverage run first asks the interpreter whether pytest-cov or coverage is there |
| Run icons in `pyproject.toml`'s text (entry points, PDM's and Hatch's scripts) | A Python file is in the index and the file is open; computed from the text, nothing started |
| `poetry install`, `pdm install`, `hatch env create`, `pdm run`, `hatch run` | The user clicks the row (or its run icon); the tree is read again (files only) when an install ends |
| debugpy into WEEP's `adapters/debugpy` (`uv pip install` or `pip install --target`) | The user clicks the missing adapter's link; once, never updated |
| A `weep.python-attach` row's connection to `host:port` | The user debugs the row |
| Memory, Disassembly, data breakpoints | Not in a Python-only folder (debugpy is no native debugger) |
| "Python REPL" in the `+` chooser and Goto's Tools; `python/console/*` and `weep/python/console/*` in Actions; "Send to Python REPL" in the editor's menu | A Python file is in the index (the menu's row: the editor shows a Python file) |
| The console's interpreter (`python -u -c <driver>`) | The user runs New Python REPL Tool, Jump to Python REPL Tool, Send to Python REPL, or Enter in a console whose process ended |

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

**The quiet test again for the finished pack** (2026-12-22, lane `py-int`): `quiet.py` on the
52 scenes with WEEP steps but the seven `web-*` ones (the 51 of 2026-12-20 and `py-repl`'s
`python-console`), the joined tree's release build against `bfc6518`'s (built from `git
archive` by `py-proj`), each played on its own (displays 406 to 411 and 412 to 417, six at
once), then compared with `--compare-only`; inside `shell.nix`, a `nix-shell` of Pillow,
`strace`, basedpyright, Pyright, Ruff, uv, gdb, Poetry, pipenv, PDM, Hatch and a Python
holding pytest, pytest-cov, coverage and debugpy; scratch XDG cache, uv and npm caches.

| What | Result |
|---|---|
| Scenes | 52 a build, the driver's exit 0 in each |
| Shots | 372 a build; 346 the same to the pixel |
| Programs | the same set from both, scene by scene: `git`, `cargo` (and `.cargo-wrapped`), `rustc`, `rust-analyzer` and its proc-macro server, `harper-ls`, the terminal scenes' `bash`, `sh`, `ps`, `clear`, `dircolors`, `seq`, `less`. No `python`, `poetry`, `pipenv`, `pdm`, `hatch`, `uv`, `pip`, `basedpyright-langserver`, `pyright-langserver`, `ruff`, `gdb` or debugpy |
| Command lines | the same in 51 scenes; in `leftovers` `bfc6518`'s build also ran `git show HEAD:.hidden` once (a file's HEAD text for the gutter, whose scene names no `.hidden`: a file the Goto panel's preview showed for a moment while the query was typed, no shot taken then; both builds' shots of the scene are the same to the pixel) |

The 26 shots that differ, each accounted for, all the harness's: the terminal's prompt naming
each build's fixture folder (`weep-base-407` against `weep-int-415`: 21 shots of `terminal`,
`terminal2`, `terminal-linux` and `terminal-scroll`) and the tab's tooltip naming it (`tabs`
`tooltip`); the attach list's processes (`debug` `attach`: the kernel threads listed in another
order); the caret's blink (`smart` `parameter-info`, and its mark on the scroll bar in `run`
`run-json`); the moment `cargo check` answered (`run` `clean-click`: "cargo check" against
"cargo check: checking..."). Nothing of the pack shows in any scene on this Rust fixture.

## The network

Nothing of the pack reaches the network by itself. The manifest help asks PyPI only while the user's own `weep.pypi.registryLookups` is on, and never for a project that names another index (rung 5, "The network"). The installs on a click do (npm's registry
for basedpyright, PyPI through uv for Ruff; the project's install and a requirements file's,
Poetry's, PDM's and Hatch's, rung 5; debugpy into WEEP's folder, one wheel from the index the
user's uv or pip is set to, PyPI by default: `debugpy` 1.8.23, 3.8 MiB, on 2026-12-22), as the
web servers' do; uv is told to download no Python. The probe and discovery run nothing that installs (no pyenv, asdf or mise shim). No
test reaches the network.

## Ids of WEEP's own

In `docs/weep-ids.md`, "The Python pack": the settings prefixes `weep.basedpyright.*`,
`weep.python.*`, `weep.pyright.*`, `weep.ruff.*`; the cache files `test-reporters/weep_pytest.py`,
`weep_unittest.py`, `weep_protocol.py`; the folders `servers/pyright`, `servers/ruff` and
`adapters/debugpy` (a debugpy put there by hand is found); the toolchain keys `uv:<name>`,
`pyenv:<name>`, `asdf:<version>`, `mise:<version>`, `conda:<name>`; rung 5's setting
`weep.pypi.registryLookups` and the cache folder `pypi/`; the run.json type
`weep.python-attach` (2026-12-22). The console (2026-12-22) adds the
actions `weep/python/console/send`, `weep/python/console/interrupt` and
`weep/python/console/restart` (Fleet's own `python/console/new-tool` and
`python/console/jump-to-tool` beside them) and the console's protocol with its driver;
2026-12-24 adds the setting `weep.console.keepHistory`, the folder `console-history/` and the
protocol's `t` and `c` frames (those three under no language's name). The
common tools' `layout.json` keys `buildChoicesByTool` and `exceptionBreakpoints[].adapter`
(2026-12-22) are listed under "The common tools (M12)" there: they name no language.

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

The console, 2026-12-22 (`lane/py-repl`), the release build under `xprobe.py` (display 321,
scale 2, scratch config and home) on a folder holding one `main.py` (a class, two functions,
a main guard), Python 3.13.18 on `PATH`, no `.venv`; the tui skin by `weep.skin` written into
the run's settings while WEEP ran:

| Surface | Fleet skin | tui skin |
|---|---|---|
| Actions, "python repl": New Python REPL Tool, Interrupt, Restart, Send to Python REPL, Jump to Python REPL Tool | Seen | Not seen |
| The tool in the bottom panel ("Python REPL"), the version line and the interpreter's path over the first block | Seen | Seen |
| An entry and its value (`1 + 1`, `2`), its time and "rerun" | Seen | Seen |
| An entry over two lines: the lines typed above the field, indented after `:`, run on the blank line; the block's band with both lines coloured | Seen | Seen |
| A traceback in `text.dangerous` (`ZeroDivisionError`, `NameError`) | Seen | Seen |
| `input()`: the prompt and the answer on one row | Seen | Not seen |
| The working folder the workspace's root (`os.getcwd()`) | Seen | Not seen |
| The editor's menu on a Python file: "Send to Python REPL" first; `def add` sent from its head and called | Seen | Not seen |
| Ctrl+C on `while True: time.sleep(0.1)`: `KeyboardInterrupt`, 2.2 s | Seen | Not seen |
| Up twice: the two-line entry back above and in the field | Seen | Seen |
| `exit(3)`: "Process finished with exit code 3", the hint "Enter starts a new process"; Enter: a new interpreter, a new namespace | Seen | Not seen |
| Restart: "Restarted", a new version line | Seen | The link in the rule seen, not clicked |
| A second console: two "Python REPL" tabs, each its own process | Seen | Seen |
| 2026-12-24 (`pack-fixes`): `hunter2secret` typed while a `subprocess` slept: it ran as an entry (`NameError`), Up gave the entry before it, the history file does not hold it | Seen | Not seen |
| 2026-12-24: Tab on an object whose `__dir__` sleeps 600 s, then Ctrl+C: the console goes on and `kept` still has its value | Seen | Not seen |
| 2026-12-24: a Hatch matrix of 10,000,000 combinations: 100 rows and "9999900 more combinations of Hatch's matrix not shown" | Seen | Not seen |
| `PYTHONPATH` from `python.extraPaths`, a chosen `.venv`, a large selection, the queue of entries sent while one runs, Windows' interrupt | Tested (library), not seen | Not seen |

Found on screen and fixed the same day: Up and Down did nothing (the field takes the arrows
unless the console's context binds them, as the Debugger Console's does); the list did not
follow its end when the bottom band grew with lines typed; in the tui skin the field's own
`›` stood under the first typed line's, and the field's text sat two cells left of the lines
above it (the last fix built, not looked at again; seen on 2026-12-22, `py-int`, below, with
the first line's one-cell slip fixed).

**The quiet test** for the console (2026-12-22): `tools/fleet-probe/scenes/python-console.json`
through `quiet.py` (display 322, WEEP under `strace -f`) on the Fleet fixture, which has no
Python file: Actions searched for "python" and for "repl", Goto's Tools for "python", the
editor's menu on `src/main.rs`. Four shots: "Nothing found" for "python" in Actions and in
Tools, no Python REPL row among "repl"'s matches, the editor's menu without "Send to Python
REPL". Programs WEEP started: `git`, `cargo` (`.cargo-wrapped`), `rustc`, `rust-analyzer` and
its proc-macro server; no `python`. Only this build was played (no build before the console
was compared with it): the scene is new, and it checks for absence.

The first coverage run on screen listed hundreds of the Nix Python's own library files (bare
`--cov`); fixed the same day (rung 3, Coverage). pytest leaves `.pytest_cache` and
`__pycache__` in the project, as the user's own run does.

Found there: the fixture's first `.venv` broke while WEEP ran (the Nix store collected the
interpreter it linked to), and a test run said "Could not start: No such file or directory"
for the environment discovery had found when the workspace opened; discovery is not run again
on its own (since 2026-12-22 a start finds them again and says so, below). Made anew the
environment ran. Seen and not the pack's: the Debug tool's process
row shows the Rust monogram for every launched session (`debug_tool.rs`' `session_icon`, an
estimate since M8, the web pack's sessions too; fixed 2026-12-22, below); the interpreters' rows
in "Toolchains" were told apart only by their paths (since 2026-12-22 each has its tag).

The 2026-12-22 pass (`lane/py-proj`), the release build under `xprobe.py` (displays 340 and
341, scale 2, scratch config and home) on a fixture `pyfx`: a `pyproject.toml` with `[project]`
(two scripts, a GUI script, an extra) and Poetry's tables (a `dev` group, an optional `docs`
group), `greet.py`, `src/pyfx/`, a `.weep/run.json` with a `weep.python-attach` row (port 5678,
`pathMappings` `.` to a copy of the fixture's `greet.py` in another folder) and a `python` row;
the debuggee `python -m debugpy --listen 127.0.0.1:5678 --wait-for-client greet.py` started in
that other folder by a Python holding debugpy; WEEP's own interpreter (Python 3.13.18 on `PATH`)
without debugpy; no basedpyright or Ruff on `PATH`.

| Surface | Fleet skin | tui skin |
|---|---|---|
| Run icons on `pyfx`, `pyfx-report` (`[project.scripts]`) and `pyfx-gui` (`gui-scripts`) in `pyproject.toml`'s gutter | Seen | Seen (`▶`) |
| The Poetry project's tree: `pyfx 0.4.0`, the three scripts, "Install poetry install", "Optional dependencies 0 of 1", "Dependency groups 1 of 2", "Installs run through poetry ([tool.poetry])" | Seen | Seen |
| The `weep.python-attach` row in Run & Debug; Debug attaching with no debugpy in WEEP's interpreter, the stop at the breakpoint set in the workspace's `greet.py` while the debuggee ran the other folder's copy (`pathMappings`), its frames `greet` and `<module>` | Seen | Seen |
| "No debug adapter found" for the `python` row with "Or install it into WEEP's own folder (...): uv pip install --no-python-downloads --python ... --target .../adapters/debugpy debugpy" and the link | Seen | Seen |
| The link clicked: debugpy 1.8.23 put into the scratch config's `adapters/debugpy`, then the `python` row debugged and stopped at the breakpoint | Seen | Not tried (the link's place differs; not clicked) |
| The Debug tool's process rows: the attach's debug icon, the launched `python` row's Python icon | Seen | Not drawn (the tui row shows the state's dot) |
| The Breakpoints tool's exception filters after a JavaScript and a Python session | Not seen: the group is hidden (`SHOW_BREAKPOINT_EXTRAS`) | Not seen |
| PDM's and Hatch's rows, a check box's line for Poetry, the tree read again after an install, a marker's hint | Tested, not seen (but the line: seen in the joined tree, below) | Not seen (the same) |

Found there and fixed: a `pathMappings` `localRoot` of `.` went to debugpy as `<root>/.`, which
it did not match against the breakpoint's file, so the first attach ran past the breakpoint
(`.` is now dropped; tested). And rule 4 by hand: the same `pyproject.toml` beside a `main.rs`
and no Python file shows no run icon, and "Python" finds nothing in Goto's Actions.

Environments and paths, 2026-12-22 (`lane/py-env`), the release build under `xprobe.py`
(displays 330 to 333, scale 2, scratch config and home, `bash` as the shell) on a fixture
`pyws`: `pyproject.toml` with `[tool.poetry]` (`package-mode = false`), `main.py` importing
`vendored_mod` from `vendor/`, `api/Pipfile` with `api/app.py`; a Poetry environment made by
`poetry env use python3` and a pipenv one by `pipenv --python python3`, both offline, kept in
scratch folders named by `POETRY_VIRTUALENVS_PATH` and `WORKON_HOME`; basedpyright, Ruff,
Poetry and pipenv on `PATH`.

| Surface | Fleet skin | tui skin |
|---|---|---|
| "Toolchains": "Python 3.13.18 (Poetry)" checked (detected for the root's project), "Python 3.13.18 (pipenv)" (the `api` project's), "Python 3.13.18 (system)", each with its path | Seen | Seen |
| basedpyright's "Import "vendored_mod" could not be resolved", then `python.extraPaths: ["vendor"]` written to the user's settings while it runs: the error gone (and the "Argument type is unknown" warning with it) | Seen | Seen |
| A new terminal: `VIRTUAL_ENV` the Poetry environment, `command -v python` its `bin/python`, `sys.prefix` the environment | Seen | Seen |
| The environment deleted from the terminal, then the main guard's Run: the run started under the interpreter found again, and the notification "The Python interpreter is gone" with the gone program's path (the card's text cut at its width; whole since the joined tree, below) | Seen | Not seen (seen in the joined tree) |
| Ruff's `src`, Coverage with the paths, PDM, Hatch, a uv workspace, `conda.executable`, the terminal key off, the common paths | Tested, not seen | Not seen |

**The quiet test** for what this pass can start (2026-12-22, display 333, WEEP under
`strace -f -e trace=execve` through a wrapper, Poetry, pipenv, basedpyright and Ruff on
`PATH`, a scene that waits 15 s, opens "Toolchains" through Goto's Actions and a terminal, no
file opened): on a Rust-only folder WEEP started `git`, `cargo` and `rustc` and nothing of
Python; on a folder with `main.py`, `api/app.py` and a `pyproject.toml` without `[tool.poetry]`
and no `Pipfile`, only `git` and the probe's `python3`: no `poetry`, `pipenv` or `hatch`; on
`pyws` (both markers) `poetry` and `pipenv` twice each (the workspace's probe and the
selector's), with the `python` and `file` they run themselves. The full `quiet.py` over every
scene was not run in this pass.

The joined tree, 2026-12-22 (`lane/py-int`), the release build under `xprobe.py` (displays 400
to 405, 418 and 419, scale 2, scratch config and home, `bash` as the shell) on three fixtures:
`py-env`'s `pyws` (a Poetry environment and the `api` folder's pipenv one, made offline in
scratch folders), `pdmfx` (`[project]` with three requirements, two of them with markers,
`[tool.pdm.dev-dependencies]` and `[tool.pdm.scripts]`, an empty requirements file, a `.venv`)
and `hatchfx` (`[tool.hatch.envs.default]` and `docs` with their scripts); Poetry, pipenv, PDM,
Hatch, basedpyright and Ruff on `PATH`:

| Surface | Fleet skin | tui skin |
|---|---|---|
| A new console under the Poetry environment: its path over the first block; `sys.prefix` and `VIRTUAL_ENV` that environment; a new terminal's `VIRTUAL_ENV` and `command -v python` the same | Seen | Seen |
| The console: two lines typed above the field, the field's text in their column (and on a first line in the entries' code column), the block run; `input()` asked and answered ("name? weep", then `'weep'`); `exit(3)` and "Process finished with exit code 3"; Enter: a new interpreter, `1 + 1` | Seen | Seen |
| The environment deleted from the terminal, then New Python REPL Tool: the warning "The Python interpreter is gone" with both paths whole, the console started under the interpreter found again (the `api` folder's pipenv environment) | Seen | Seen |
| PDM's tree: `pdmfx 1.2.0`, the script, "Install pdm install", the requirements file, `hello` and `check` with their commands ("lint && test"), "Optional dependencies 0 of 1", "Dependency groups 2 of 2", "Installs run through pdm ([tool.pdm])" | Seen | Seen |
| Hatch's tree: "Install hatch env create", `default` "2 packages", `docs` "1 package, extras docs" | Seen | Seen |
| Run icons on `[tool.pdm.scripts]` and `[tool.hatch.envs.*.scripts]` entries in `pyproject.toml` | Seen | Seen |
| The marker hints: "not for Python 3.13: its marker" after `tomli`'s (`python_version < "3.11"`) and `colorama`'s (`sys_platform == "win32"`) | Seen | Not looked at |
| 2026-12-24 (`py-left`): the hints by their part, "not for Linux: its marker" after `colorama`'s and "not for Python 3.13…" after `tomli`'s; a Hatch matrix's four environments in the Python tool | Seen | Seen |
| 2026-12-24: the console's completion list (opened, narrowed, a name taken) | Seen | Seen |
| 2026-12-24: sends walking the file's statements; the history of an earlier run on Up; `python.extraPaths` after Restart | Seen | Not looked at (the Fleet skin's code) |
| A script added to `pyproject.toml` from the terminal (the tree unchanged, the corner's Reload Projects shown), then the requirements file's install run from its row: when it ended the tree held the new script | Seen | Seen |
| `poetry install` run from its row with `poetry.executable` set; PDM's and Hatch's installs run from the tree | Tested (the row's program; the installers against the real tools), not seen | Not seen |

**The Fleet fixture with Python's marker files and no Python file** (2026-12-22, displays 418
and 419, each build under `strace -f -e trace=execve`): `make-fixture.py`'s workspace with a
`pyproject.toml` holding `[project]` (a script, a requirement with a marker), `[tool.poetry]`,
`[tool.pdm]`, `[tool.hatch.envs]` and `[tool.uv]` tables, `poetry.lock`, `pdm.lock`,
`uv.lock`, `hatch.toml`, `Pipfile` (and `api/Pipfile`), `requirements.txt`, `.python-version`
and `setup.cfg`; Poetry, pipenv, PDM, Hatch, uv, basedpyright, Ruff and a Python with pytest
and debugpy on `PATH`. A scene: `pyproject.toml` opened, Actions searched for "Python", the
toolchain selector, a terminal with `echo "VE=$VIRTUAL_ENV"`. This build and `bfc6518` alike:
no run icon or hint in `pyproject.toml`, "Nothing found" for Python, the status bar's "Rust
1.100.0", `VE=` empty; their four shots differ only in the fixture's folder name (title, tree
root, prompt). Programs started, the same in both: `git`, `cargo` (`.cargo-wrapped`), `rustc`,
the terminal's `bash` and `dircolors`. No `python`, `poetry`, `pipenv`, `pdm`, `hatch`, `uv`,
basedpyright or Ruff.

## Left

What truly remains of the pack, as of 2026-12-24:

- **Windows and macOS**: nothing of the pack has run on either (the layouts `Scripts`,
  `Lib/site-packages` and `.exe` are in the code). For Windows it compiles and its gpui-free
  tests passed under Wine on 2026-12-20; `py-env`'s pass was checked to compile for Windows
  (`tools/windows/cross.sh check`, its Wine tests not run), and so does the joined tree
  (`check --workspace --all-targets`, 2026-12-22, `py-int`; Wine's tests not run). `docs/platform-checks.md`, "Python", lists what to look at on each, today's
  work included (items 8 to 13): Poetry's cache `%LOCALAPPDATA%\pypoetry\Cache`, pipenv's
  `~/.virtualenvs`, the terminal's `PATH`, debugpy's install into WEEP's folder (uv's
  `Scripts`, a `.exe` interpreter), the console's interrupt (no SIGINT for a process without a
  console there: the console says so and Restart remains), an entry point's `.exe` launcher
  run as a zip under Coverage, and (item 14, 2026-12-24) the console's history file
  and its completion there.

The small leftovers, each named by the pass that left it:

- Rung 5's manifest help: the five items listed in its part (above) stay out, the owner's
  decision of 2026-12-22.
- The project (`py-proj`): Poetry's, PDM's and Hatch's installs with packages to fetch were not
  run (the tests' groups are empty: no network); PDM's `--without` leaving a group out is read
  from its help, not seen; a Hatch matrix's `overrides` are not read (`py-left`); PDM's and
  Hatch's scripts are run, not debugged (they are command lines of their tools).
- The console: Fleet's own console was not seen (it needs Fleet's IntelliJ backend: a machine
  with it, or the network for its download, and a probe there); a variables view (`py-left`
  says why above); completion after a call or an index and inside a string or a path; a
  Settings row for `weep.console.keepHistory`.
- Environments (`py-env`): Hatch's environments only through the probe (none from files); the
  terminal's plain activation leaves the prompt's `(name)`, `deactivate` and conda's
  `activate.d` scripts out (decision 5 of "Environments and paths"); Fleet's own forms for the
  Settings rows of `python.extraPaths`, `python.useCommonExtraPaths` and the three executable
  keys were not seen, so the keys work from `settings.json` alone and have no row.
- The Breakpoints tool's exception group stays hidden (`SHOW_BREAKPOINT_EXTRAS`, the owner's
  choice of the twenty-fourth pass: "2026-12-22: the three passes joined"), so each adapter's
  own filter rows are built and tested, not seen.

## Out, and why

- **Django, Flask, FastAPI** (Fleet's `django`, `flask`, `fastapi` types and `manage.py`'s run
  anything): the roadmap leaves the frameworks out of the pack.
- **Jupyter notebooks**: their own decision (the roadmap's "Later or never").
- **What needs PyCharm's engine**: its refactorings beyond what the servers send, its own
  inspections, the scientific mode, the profiler's views, remote interpreters (SSH, WSL,
  Docker).
- **Downloading an interpreter** (rule 4): a missing one is said with its install line.
