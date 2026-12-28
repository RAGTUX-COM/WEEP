# C and C++ in WEEP

WEEP uses separate tree-sitter grammars for C and C++. Highlighting, folding,
comments and the Symbols tool work with Smart Mode off. The Symbols tool
lists a member function defined outside its class under the class when the
file declares it. WEEP reads `.hpp`, `.hh` and `.hxx` as C++ and `.h` as C,
but a `.h` is read as C++ when its folder holds a C++ source of the same name
and no C source of that name (`shape.cpp` beside `shape.h`), or C++ sources
and no C source at all. A folder of a C project, or of headers alone, keeps
its headers C. Extensions are matched without regard to case, so `.C` and
`.H` are C too, as on Windows and on any volume that does not keep the case
apart. The compiler flags clangd uses for a header can depend on the source
file that includes it.

## Enable Smart Mode

1. Install clangd and put it on `PATH`. Check with `clangd --version`.
2. Open the project folder and a C or C++ file. Turn on Smart Mode.
3. For project-specific include paths and defines, give clangd a
   `compile_commands.json` or `compile_flags.txt`. A CMake project gets one
   the first time WEEP configures it (below).

C and C++ share one clangd process per project root. For a compilation
database outside clangd's search path, set `lsp.clangd.arguments` in your
user settings and restart Smart Mode. WEEP ignores launch arguments in
the workspace's `.weep/settings.json` (or Fleet's `.fleet/settings.json`).

```json
{
  "lsp.clangd.arguments": ["--compile-commands-dir=/path/to/build"]
}
```

`lsp.clangd.compilation.databases` is Fleet's key for the same: a list of
`compile_commands.json` files, absolute or
against the workspace folder. Of several, clangd is given one file joined from
them, kept in WEEP's cache; where two name the same source file, the first
one's flags are taken. The files are read when Smart Mode starts, so restart
it after one changed. A workspace's settings may name only files inside the
workspace; your own may name any.

```json
{
  "lsp.clangd.compilation.databases": ["app/build/compile_commands.json", "lib/build/compile_commands.json"]
}
```

WEEP tells clangd of a CMake project's build folder itself when clangd would
not find it (a preset's folder such as `out/build/dev`) and neither your
arguments nor that key name one.

**Switch Header/Source** (`weep/switch-source-header`, in Goto's Actions; no
key is bound) opens the header of the source file in the editor, or the
source of the header, as clangd finds it. Lines a preprocessor condition
leaves out (`#if 0`, the branch of an `#ifdef` not taken) are drawn in the
comment colour while Smart Mode is on.

The gutter marks classes that others derive from, and virtual functions that
are overridden or that override another's. A click on a mark goes to the other
declaration, or lists them when there are several. **Type Hierarchy**
(`weep/type-hierarchy`) shows the subtypes and supertypes of the class at the
caret in the Hierarchy tool.

## CMake projects

A folder with a `CMakeLists.txt` gets the build tool's tool, named **CMake**
(Goto's Tools, or the `+` of a panel). It shows the project, its configure
and build presets as check boxes (one of each is chosen), and, once the
project is configured, its targets: programs, test programs, libraries and
custom targets, each with what it starts (Run, Debug, Build), and a **CTest**
row where the project has tests. The project's own row configures it, builds
everything and runs CTest.

WEEP runs CMake only when you start something. Opening the folder, opening
the tool and reading the project read files and start nothing. The first
Run, Build or Configure configures the project, then builds, then runs; the
tool reads the targets again when it ends.

### The build folder

WEEP builds where the project says, and decides by reading files:

1. With `CMakePresets.json` or `CMakeUserPresets.json`: the chosen configure
   preset's `binaryDir` (the first preset until you choose one). WEEP
   configures with `cmake --preset <name>`.
2. Else a folder you already configured for this project, at most three
   levels below it (`build/`, `out/build/x64-debug/`, ...), `build` first,
   then the one configured last.
3. Else WEEP's own: `build` beside the top `CMakeLists.txt` (where
   `cmake -B build` would put it, and where clangd looks by itself), or
   `build-weep` when a `build` folder holds something else. WEEP configures
   it with Ninja when Ninja is on `PATH` (on Windows only inside a developer
   prompt, or with `CC` or `CXX` set; else Visual Studio's generator), and
   with the `Debug` build type.

Every configure turns `CMAKE_EXPORT_COMPILE_COMMANDS` on, so clangd finds the
project's flags. CMake honours it only with the Makefile and Ninja generators: on
Windows outside a developer prompt (Visual Studio's generator) no
`compile_commands.json` is written, so clangd likely lacks the project's flags
there (not seen yet). WEEP writes its own file API query into the build folder
(`.cmake/api/v1/query/client-weep/`) and reads CMake's reply for the
targets; a folder another IDE configured is read as well.

A build's compiler errors and warnings (GCC's, Clang's and MSVC's) and
CMake's own errors go to the Problems tool, at their file and line.

## Run a target

Click the run icon on a `main` function in a source file of an executable
target, or on an `add_executable` line in a `CMakeLists.txt`; an `add_test`
line runs that test through CTest. Or run a target from the CMake tool. To
keep a configuration, add a `weep.cmake` row to `.weep/run.json` (a type
of WEEP's own: Fleet has none for CMake):

```json
{
  "configurations": [
    {
      "type": "weep.cmake",
      "name": "hello",
      "target": "hello",
      "args": ["--verbose"]
    },
    {
      "type": "weep.ctest",
      "name": "unit tests",
      "args": ["-R", "^unit"]
    }
  ]
}
```

A `weep.cmake` row builds its target, then runs the executable with `args`
in `workingDir` (the workspace folder unless the row names one). Instead of
`target`, `file` names a source file and runs the executable that compiles
it. `"action": "build"` only builds (everything, without a target), and
`"action": "configure"` configures again. `project` names the folder of the
top `CMakeLists.txt` when it is not the workspace folder; `preset`,
`buildPreset` and `config` (a multi-configuration generator's, `Debug` by
default) choose the build. A `weep.ctest` row builds everything, then runs
CTest with its `args`.

WEEP has no toolchain selector for C and C++: the compiler is the one CMake
finds (`CC`, `CXX`, `PATH`), or the one the compilation database names.

## Debug a target

Debug a `weep.cmake` row (Alt+Enter in **Run & Debug**, or the Debug item of
a run icon or of a target in the CMake tool). WEEP builds the target, then
starts it under `lldb-dap`, which must be on `PATH`. Build with debug
information: WEEP's own build folder uses the `Debug` build type.

A program built some other way is debugged through a `command` row that
points at the executable. On Windows, include the `.exe` extension.

```json
{
  "configurations": [
    {
      "type": "command",
      "name": "Debug hello",
      "program": "$PROJECT_DIR$/build/hello"
    }
  ]
}
```

Rebuild the executable after you change the source.

## Tests

GoogleTest and Catch2 tests get run icons in the gutter of a C++ file that
includes `gtest/gtest.h` or Catch2's header and is in a CMake project: on
`TEST`, `TEST_F`, `TEST_P` and `TYPED_TEST` lines, and on `TEST_CASE`,
`SCENARIO` and `SECTION` lines. A test runs as its target's test program,
and the Tests tool shows the tree, the results, the output and, for a failed
assertion, its file and line. **Rerun Failed** runs the failed tests alone.
A `weep.cmake` row whose target links GoogleTest or Catch2 runs in the Tests
tool too, and so does a `weep.ctest` row (CTest's tests, by name).

A Catch2 test case holds the sections it entered as rows of its own, with
their own result, time and failure. A section's row goes to its line, and
Debug runs its case down to it; **Rerun Failed** runs a failed section's case
whole. Sections are known once the case has run: a listing has the cases
alone.

A test that `gtest_discover_tests` declared to CTest has a name CTest gave it
(`unit.Some/Sides.NoneIsNegative/7`, by its value). Its row still goes to the
`TEST` line in the source. Debug on a row of CTest's asks `ctest` for the
test's command first, for at most 20 seconds, and says why where it gets none.

## Coverage

**Run with Coverage** (Alt+Enter in **Run & Debug**, a test's run icon, or the
Coverage tool) measures the lines a test program or CTest's tests ran. It
takes a `weep.cmake` row that runs a GoogleTest or Catch2 program, or a
`weep.ctest` row; with neither, CTest runs all the project's tests.

WEEP builds the tests a second time, instrumented, in a folder of its own
beside the build folder: `out/dev-weep-coverage` for `out/dev`. The build
folder itself is only read. The new folder keeps version control away with a
`.gitignore` of its own and may be deleted at any time; the first run builds
everything, later ones what changed.

- With a preset, the folder is configured with that preset (its generator,
  variables and toolchain), only elsewhere. A `CMakeLists.txt` or a preset
  that names the build folder in full, not as `binaryDir` or
  `CMAKE_BINARY_DIR`, still means the other one. Of a build preset only the
  configuration is taken.
- Without one, the options, package folders, compilers and flags of your build
  folder's `CMakeCache.txt` are carried over, with the `Debug` build type.
- **GCC** 9 or later: `--coverage`, read by `gcov`, which comes with GCC.
- **Clang** (and Apple's): its source-based coverage, read by `llvm-profdata`
  and `llvm-cov` of the compiler's version (Debian and Ubuntu: `llvm-<version>`;
  Fedora: `llvm`; macOS: Xcode's tools). A tool that is missing or of another
  version is said with what installs it.
- **MSVC and clang-cl**: not measured, and said so.

A row of one test program shows the sources of that target and of the
project's libraries it links; CTest shows all. Sources outside the project
folder and those `FetchContent` brought are left out. With Clang the `main` of
a program that did not run is missing, not counted as unrun (`llvm-cov` looks
it up by its name, and another program's `main` ran).

## Not there yet

A CMake grammar (`CMakeLists.txt` is plain text
with `#` comments); clangd's AST view; an install of clangd; coverage with MSVC; Catch2's tests by
name in CTest (`catch_discover_tests`) going to their source line. On macOS and Windows
none of this has been run yet (for Windows it compiles, and its unit tests pass under Wine).
