# Java and Kotlin: the pack

The roadmap's pack 7 (IntelliJ IDEA's ground, size XL): Java and Kotlin on the JVM, with
Gradle and Maven. This file is the plan, the list of what will be missing, and the record of
the rungs built. Rungs 0 and 1 were built with the plan (`lane/java0`, 2026-12-22), rungs 2 to
5 by five lanes the same day ("The lanes for rungs 2 to 5"), and the six were made one tree by
`lane/java-int` ("The join", which says what the pack is as it stands, what was seen and what
is left). Rung 6 is candidates only.

The owner was away when the plan was written: where a choice was the owner's, the lane took the
recommended option and went on, as the Go pack did. Each such choice is in "For the owner".

Claims carry the probe's tags where it matters: **read** (a file or a public page),
**observed** (seen or captured running here), **inferred**, **recalled** (from memory,
unchecked).

## Sources

- The probe of IntelliJ IDEA 2026.3.1 (IU-263.8311.190): `jetbrains-probe/idea/reports/`
  `00-synthesis.md` (start there), `01-static.md` (the install read), `02-live.md` (the IDE
  watched; its Maven pass was not reached). Clean room: no class file opened.
- The open tools, each run on this machine on 2026-12-22 in scratch folders (NixOS, nixpkgs'
  packages unless said), most under `strace`:

  | Tool | Version | Licence | Checked how |
  |---|---|---|---|
  | Eclipse JDT LS | 1.58.0 | EPL-2.0 | run: requests, network, files written, imports |
  | java-debug (JDT LS plugin) | 0.53.2, of vscode-java-debug 0.59.0; 0.53.1 from Maven Central | EPL-1.0 (the jar's `Bundle-License`; the VS Code extension around it is MIT) | run: launch, attach, breakpoints, variables, evaluate, steps, hot code replace (rung 4) |
  | vscode-java-test (JDT LS plugin) | 0.43.1, of 0.45.0 | MIT | read: its jars; not run |
  | JetBrains `kotlin-lsp` | 271.4960.0 (its own release archive, SHA-256 `97f7b150...ee5ebaf`, 380 MB) | repository Apache-2.0; "partially closed-source" (read, its README) | run: requests, network, files |
  | fwcd `kotlin-language-server` | 1.3.13 | MIT | read: deprecated by its authors; not run |
  | OpenJDK | 21.0.13 (and 25.0.5 present) | GPL-2.0 with the Classpath exception | run |
  | Gradle | 8.14.4 | Apache-2.0 | run: offline, init scripts, tests, JaCoCo |
  | Maven | 3.9.12 | Apache-2.0 | run: offline, Surefire's reports |
  | google-java-format | 1.35.0 | Apache-2.0 | run |
  | ktfmt | 0.61 | Apache-2.0 | run |
  | ktlint | 1.8.0 | MIT | run |
  | JaCoCo | 0.8.14 (0.8.13 through Gradle) | EPL-2.0 | run through Gradle's plugin |
  | tree-sitter-java | 0.23.5 | MIT | built in |
  | tree-sitter-kotlin-ng | 1.1.0 | MIT | built in, vendored compact |
  | tree-sitter-groovy (murtaza64's, commit `2a6ddd5`) | ABI 15 | MIT | built in, vendored compact |
  | tree-sitter-properties | 0.3.0 | MIT | built in |

  Not in nixpkgs, so not run: `kotlin-debug-adapter` (fwcd's, recalled MIT), a standalone
  java-debug, JUnit's console launcher, palantir-java-format.
- Fleet 1.48: its id lists (`tools/fleet-probe/out/`), and a `.java`, a `.kt`, a
  `build.gradle`, a `settings.gradle.kts`, a `.properties` file and a `pom.xml` measured with
  Smart Mode off (`docs/fleet-probe.md`, "Java and Kotlin: the colours of a file").

## The fact that sorts everything

**IDEA has no language server and no debug adapter for Java or Kotlin** (read). Its analysis
runs in the IDE's own JVM; its builds run in a Gradle daemon, a Maven server or its own JPS; its
programs run under its own agents. Nothing of that engine can be carried. What the pack gets is
what the open tools give: JDT LS (Eclipse's compiler and its refactorings, which are many),
java-debug, the build tools' own command lines and reports, JaCoCo, and for Kotlin a server
that JetBrains ships itself, Alpha and partly closed.

**Fleet ran Java and Kotlin on an IntelliJ backend.** Its Smart Mode for the JVM was IDEA's
engine behind Fleet's window, so Fleet's Smart Mode cannot be compared feature for feature: the
backend is the thing WEEP cannot have. What can be compared, and was: Fleet with Smart Mode off
(the colours, the status bar's names, the "Select JDK" item, the tree's icons), and Fleet's
forms as data (run types, settings keys, action ids).

## The probe in brief

- 170 feature rows: **81 Tier 1** (the open tools give it), **52 Tier 2** (buildable from open
  data), **37 Tier 3** (IDEA's engine or a paid plugin). About 20 of the Tier 1 rows carry a
  Tier 3 remainder ("JDT's set, not IDEA's breadth").
- By area: build tools, JDK, run and test are Tier 1 and 2; Java editing is Tier 1 over JDT LS;
  the debugger is half and half; Kotlin is Tier 2 on a server of uncertain future; Groovy and
  every framework (Spring, Jakarta EE, Quarkus, Micronaut, Ktor: 27 of IDEA's 59 own plugins
  need Ultimate) are Tier 3.
- IDEA's classes of things, not rows: inspections Java 941, Kotlin 316, UAST 172, Groovy 141;
  intentions 484; live templates 108, postfix 96; about 45 Java and 20 Kotlin refactorings; 21
  run configuration types; 10 breakpoint types.
- Surprises: Kotlin's K1 is gone (K2 only); the Stream Debugger is no longer bundled; JUnit 6
  is supported; IDEA's default coverage runner is JaCoCo and never runs through Gradle; IDEA
  connects to JetBrains before its data-sharing dialog is answered; JetBrains' Kotlin server
  now has options for an EULA, licence keys and a licence server.

## What the roadmap's rules already decide

- **No project model** (rule 5): no modules, facets, SDK table or `.idea`. The build files are
  the model; JDT LS and the build tools read them.
- **Open data only** (rule 3): LSP, DAP, the build tools' command lines and report files. No
  JPS, no IDEA runners or agents.
- **Quiet until needed** (rule 4): nothing shows before a `.java` or `.kt` file is in the
  workspace; no server before Smart Mode; nothing on the network but on a `weep.` key of the
  user's own settings; an install only on the user's click, into WEEP's folder.
- **Fleet's forms first** (rule 1): the run types `gradle`, `maven`, `maven-run`,
  `java-source-run`; the keys `java.runtimes`, `gradle.autoImportOnSave`, `maven.home`,
  `maven.user.settings`, `java.debugger.reloadClassesAfterCompilation`; the action ids
  `choose-jdk`, `import-gradle-project`, `maven/import-project`,
  `debug/reload-changed-classes`. Fleet's `jps-*` types are IntelliJ's own build and stay out;
  `kmp-*` and `amper` are decision 12.
- **Android is out**: no Android plugin is bundled in IDEA 2026.3 either (read).

## Decisions

Each with its options, the evidence and what the lane proceeded on.

### 1. Java's server: Eclipse JDT LS

Options: JDT LS; none other is open and complete (Oracle's `javac`-based server for NetBeans
is tied to its VS Code extension, recalled).

Evidence (observed, 1.58.0): diagnostics, completion, hover, signature help, definition,
implementations, references, rename, formatting, code actions (quick fixes, generate accessors,
sort members, organise imports), semantic tokens, code lenses, inlay hints, both hierarchies
(the call hierarchy as a static capability; the type hierarchy as `typeHierarchyProvider: true`
to a client that declares it without dynamic registration, as WEEP does, and neither declared
nor registered, though answered, to one that declares dynamic registration: seen 2026-12-24),
32 commands of its own. It imports Gradle (Buildship, the Tooling API
8.9 inside it) and Maven (m2e, in its own process) projects. It is the server of VS Code's Java
extension, so its plugins (debug, test) come for it.

**Recommended and proceeded on: JDT LS**, started through its own launcher `jdtls` (a Python
script its releases carry, which every package manager puts on `PATH`), with the three guards of
"What makes the tools show".

### 2. Kotlin's server: JetBrains' `kotlin-lsp`, the user's own install

| Option | State | For | Against |
|---|---|---|---|
| JetBrains `kotlin-lsp` | Alpha; 271.4960.0 of 2026-12-21 | K2, IntelliJ's own analysis; runs standalone over `--stdio` (observed); hover, definition, completion, rename, code actions, hierarchies, formatting | "partially closed-source" (read); 380 MB with its own JDK 25; its options name an EULA hash, licence keys, a licence server, telemetry (off by default); no licence text for the archive itself; its diagnostics are pull-only and came back empty on a folder with no build file (observed) |
| fwcd `kotlin-language-server` 1.3.13 | deprecated by its authors in favour of the above (read) | MIT, in nixpkgs | K1-era, slow, unmaintained |
| No Kotlin server | | nothing closed | Kotlin stays at rung 0 |

Rule 3 asks for open *data*, which LSP is; the server itself is the user's program, as
`roslyn-language-server` is Microsoft's. But WEEP should not fetch a partly closed product with
an EULA on its own offer.

**Recommended and proceeded on: a row for `kotlin-lsp` (and its entry `intellij-server`) found
on `PATH`; WEEP installs none and shows the install line only.** fwcd's server is not listed.
If JetBrains closes the server behind a licence, Kotlin falls back to rung 0 and the pack loses
nothing else.

### 3. The debug adapter: java-debug inside JDT LS

Options: Microsoft's java-debug as a JDT LS plugin (MIT); fwcd's `kotlin-debug-adapter` for
Kotlin (not in nixpkgs, tied to the deprecated server); JDWP spoken by WEEP itself (large).

Evidence (observed, plugin 0.53.2 loaded through `initializationOptions.bundles`, on a Gradle
project imported offline): `vscode.java.resolveMainClass` and `resolveClasspath` answered,
`vscode.java.startDebugSession` gave a TCP port, and over it DAP launched the program, verified
a line breakpoint, stopped, listed variables, evaluated, stepped and gave the stack. It declares
conditional, hit-count, log, function and data breakpoints, step-in targets, restart frame, set
variable, completions, exception filters `caught` and `uncaught`. It is one jar (a pinned
download from Maven Central or its GitHub release with size and SHA-256, on the user's click).

For Kotlin: java-debug debugs any JVM class by JDWP; line breakpoints in `.kt` files are
recalled to work when JDT LS knows the class path, unchecked. Kotlin evaluation and coroutines
are Tier 3.

**Recommended: java-debug**; the adapter is reached through the Java server (a new seam: a DAP
session whose address comes from an LSP command). Kotlin's debugging is checked in rung 4's
lane before it is promised.

### 4. Tests: the build tool's own run, read live

| Option | For | Against |
|---|---|---|
| **Gradle's `test` task with an init script of WEEP's own** (a test listener printing a line an event), and JUnit's XML as the fallback; **Maven's Surefire** with its XML reports and its console lines | Runs what the project's build runs (IDEA's own default route is the Gradle task); no class path for WEEP to compute; needs no server | Maven gives no live event stream (reports at the end of each class) |
| vscode-java-test inside JDT LS | Live events for JUnit 4, 5, 6 and TestNG; finds tests by the compiler | Needs JDT LS up and the project imported; a second protocol of its own (`vscode.java.test.*` commands and a socket); not run here |
| JUnit's console launcher | Simple | WEEP would compute the class path itself |

Evidence (observed, Gradle 8.14.4): the init script's `beforeTest` and `afterTest` printed a
line for each test with its result, its time and the failure's first line; `--tests
'demo.AppTest.doubles'` ran one test; `build/test-results/test/TEST-*.xml` is JUnit's XML. Maven
3.9.12 wrote `target/surefire-reports/TEST-*.xml`.

**Recommended: the build tools' own runs** behind Fleet's `gradle` and `maven` types, with the
runner seam's `External`-style readers `gradle-test` and `surefire`; the gutter's icons from the
syntax tree (`@Test`, `@ParameterizedTest`, Kotlin's `@Test fun`). vscode-java-test stays a
later option for a project with no build tool.

### 5. Formatters

Options for Java: JDT LS' own formatter (Eclipse's, settings-driven, through LSP: observed);
google-java-format (stdin to stdout, observed; `--aosp` for four spaces); palantir-java-format
(not checked). For Kotlin: ktfmt (`--kotlinlang-style`, stdin, observed), ktlint (`--stdin -F`,
observed; it also lints), the Kotlin server's own (observed to answer).

**Recommended:** Java is formatted by JDT LS, or by google-java-format where the project names
it (a `google-java-format` or Spotless line in the build file is the marker; a formatter row
with a marker, as CSharpier's); Kotlin by ktfmt or ktlint where found on `PATH` and named by
the project (`.editorconfig` with ktlint's keys, a `ktfmt` plugin line), else by the server.
No formatter is installed by WEEP.

### 6. Gradle and Maven: two build tools

Options: one build tool "jvm" over both; two, as Cargo and npm are two.

They share nothing but the JVM: other files (`build.gradle[.kts]`, `settings.gradle[.kts]`,
`gradle/libs.versions.toml`, the wrapper; `pom.xml`, `.mvn/`, `mvnw`), other trees (projects
and tasks; modules, lifecycle phases, plugins' goals), other offline switches (`--offline`;
`-o`), other reports. IDEA has two tool windows; Fleet has two run types and two actions.

**Recommended: two build tools, `gradle` and `maven`, the sixth and seventh.** Each reads its
files as text for the tree (Gradle's projects from `settings.gradle*`'s `include` lines, Maven's
modules from `pom.xml`'s `<modules>`); the task list is Gradle's own (`gradle tasks --all`, run
on the user's click on the tool's reload, offline) and Maven's fixed lifecycle. The wrapper
(`gradlew`, `mvnw`) is the program when the project has one and its distribution is already
downloaded; else the `gradle` or `mvn` on `PATH` or under Fleet's `maven.home`.

### 7. The JDK as a toolchain kind, at rung 2

A toolchain is a **Java home**: a folder with `bin/java` and a `release` file, whose
`JAVA_VERSION` and `IMPLEMENTOR` lines name it with no process started (observed: nixpkgs'
OpenJDK has it under `lib/openjdk`).

Found from files alone: `JAVA_HOME`; the `java` on `PATH` (links followed); Fleet's
**`java.runtimes`** ("List of JDKs/JREs homes on the local machine"); `/usr/lib/jvm/*`,
`/Library/Java/JavaVirtualMachines/*/Contents/Home`, `C:\Program Files\Java\*` and the vendors'
folders; `~/.jdks/*` (IDEA's and Gradle's downloads); `~/.sdkman/candidates/java/*`;
`~/.asdf/installs/java/*` and mise's; `~/.gradle/jdks/*` (Gradle's toolchains).

The pin: `.sdkmanrc`'s `java=`, `.tool-versions`' `java` line (IDEA reads both, read),
`.java-version` (jenv's; IDEA does not read it), Gradle's `java.toolchain.languageVersion` and
Maven's `maven.compiler.release` read as text. A pinned version no home satisfies is said with
what is installed; **WEEP downloads no JDK** (IDEA offers Temurin into `~/.jdks`: Tier 3 by
rule 4, the install line is shown instead).

Chosen: `JAVA_HOME` and its `bin` first on `PATH` for every process under the workspace, and
handed to JDT LS as `java.configuration.runtimes` and `java.import.gradle.java.home`. The
status bar's item is Fleet's "Select JDK" (observed), the action Fleet's `choose-jdk`.

**Recommended: the kind `jdk`, at rung 2** (the Go pack's order). Until then JDT LS runs on the
`java` its launcher finds, which rung 1's row leaves alone.

### 8. Maven Central help behind a key

As npm's and Go's: with **`weep.maven.registryLookups`** true in the user's own settings, a
dependency's line in `pom.xml`, `build.gradle[.kts]` or `libs.versions.toml` gets its newest
version (inlay and a quick fix) and completion of versions, from Maven Central's
`maven-metadata.xml` (`repo.maven.apache.org/maven2/<group path>/<artifact>/`), a plain file
per artifact. Never for a coordinate a private repository of the build file would serve (any
`repositories` entry but Central and Google's makes the file's lookups stop unless the group
is on a list of the user's), never for a `SNAPSHOT`, never from a workspace's settings.

**Recommended: one key for both build tools, off by default**, at rung 5.

### 9. Installs

Nothing has a package manager that installs into a folder: JDT LS is an archive
(`download.eclipse.org/jdtls/milestones/<version>/`, with a `.sha256`), java-debug a jar,
`kotlin-lsp` an archive of JetBrains'.

**Recommended:**
- **JDT LS**: found on `PATH` (`jdtls`); rung 1 shows the install line. A pinned archive with
  size and SHA-256 on the user's click into WEEP's folder is the rule's route and needs a
  common seam the server rows lack (`weep-dap`'s `install.rs` has it for adapters): listed for
  the owner, built with rung 2's lane or after it.
- **java-debug**: the pinned jar on the click, through `weep-dap`'s installer (rung 4).
- **`kotlin-lsp`**: never by WEEP (decision 2).
- **A JDK, Gradle, Maven**: never by WEEP. The wrapper's own download of a Gradle or Maven
  distribution is the user's click (decision 10).

### 10. What a click may fetch

The Go pack's decision 12, kept: what WEEP starts on its own (servers, imports, probes) fetches
nothing; what the user starts by a click (a run, a test run, a debug session, a build tool's
row, "Reload project") runs the build tool as the user's own shell would, with the user's own
network. So a `gradle` or `maven` row is not given `--offline`; JDT LS' import is.

One addition the JVM needs: JDT LS' import is WEEP's start, not the user's click, and with a
cold cache it fails offline (observed: Gradle says "No cached version of ... available for
offline mode", Maven "Cannot access central ... in offline mode"; a Maven project then gets no
help at all, a Gradle one only its own sources). The card's line says so with the click that
fixes it: the build tool's own `gradle build` or `mvn dependency:go-offline`-style row, run as
the user's act, after which the offline import finds everything.

### 11. One pack; scripts; Groovy

- **One pack, `jvm`** ("Java and Kotlin"): the two languages share the JDK kind, both build
  tools, the adapter and the test readers. Two packs would each need the other's rows.
- **Groovy** is rung 0 only: text for `build.gradle`, `settings.gradle`, `Jenkinsfile` and
  `.groovy` files. No server (the open ones are unmaintained, recalled), no run type.
- **Kotlin scripts** (`.kts`): a row of their own, "Kotlin Script" as Fleet names it, with
  Kotlin's grammar and **no server**: a Java project's `build.gradle.kts` must not start
  Kotlin's server. Whether the Kotlin server serves Gradle's Kotlin DSL is checked at rung 5.
- **`pom.xml`**: WEEP's main has no XML grammar, so it has no row and stays plain text. A
  bundled `xml` pack of its own (tree-sitter-xml, recalled MIT) serves it and C#'s project
  files; not this pack's to add.
- **`.properties`**: a row, text only.

### 12. Kotlin Multiplatform, Amper, Android: out

Fleet's `kmp-app`, `kmp-test` and `amper` types and its Xcode link are a product of their own;
Android needs its SDK and plugin. A KMP project's JVM target still works as a Gradle project.

### For the owner

Every choice the lanes and the join made with the owner away, in one list (the lanes each
numbered their own from 16; the join renumbered them). Each stands as built until the owner
says otherwise; where there is a real alternative it is named, and **R** marks the join's
recommendation where it is not simply "keep".

The servers and the network (rungs 0 and 1):

1. **Decision 2**: Kotlin's server is JetBrains' partly closed `kotlin-lsp`, the user's own
   install, never fetched by WEEP. The alternative is no Kotlin server at all.
2. **The network guard is `-Djdk.net.hosts.file`** in `JAVA_TOOL_OPTIONS` ("What makes the
   tools show"), and the key that lifts it is **`weep.jvm.network`**, the user's own. It is a
   blunt switch: with it off the JVM resolves no host name at all.
3. **JDT LS imports run by default, offline** (decision 10): a Gradle import starts a daemon
   and runs the project's build scripts once Smart Mode is on, as gopls runs `go list` and
   roslyn-ls evaluates MSBuild. The alternative (imports off until a click) keeps help to one
   file at a time.
4. **A Gradle import writes `.gradle/` and `bin/` into the project, a Maven one `target/`**
   (the build tools' and JDT's own output; the Eclipse files are kept out). Not avoidable short
   of imports off.
5. **A saved build file is imported again, offline**
   (`java.configuration.updateBuildConfiguration` `automatic`). True in the app only since
   2026-12-24, and since then also for one another program changed ("The files JDT LS is told
   of"). Since the join Fleet's
   `gradle.autoImportOnSave` governs it: switched off, JDT LS' key is `disabled` (point 44).
6. **Java's syntax errors are not problems** (rung 0): tree-sitter-java lags the language
   (Java 25's `import module` reads as an error), and JDT LS reports syntax errors itself.
7. **No JDT LS install on a click** (decision 9): the line only. **R**: keep until asked;
   JDT LS' milestone archives are unsigned tarballs of some 50 MB with a Python launcher.
8. **Rows' names and ids**: the pack `jvm`; rows `java`, `kotlin`, `kotlinscript`, `groovy`,
   `java-properties` (VS Code's ids); servers `jdtls`, `kotlin-lsp`.
9. **What the day's lanes left in the owner's real home** ("The join", "The owner's home"):
   removed on the owner's word (2026-12-22): `~/.m2`, `~/IdeaProjects` and
   `~/.eclipse/592496987_linux_gtk_x86_64`, each made that morning.

The JDK (rung 2, lane A):

10. **Decided by the owner (2026-12-22): the JDK aligns with the .NET SDK.** With nothing
    chosen the detected JDK is shown, not applied: no process of the workspace and no new
    terminal gets `JAVA_HOME` or a JDK's `bin` on `PATH` from WEEP until the user chooses a JDK
    (the selector, `choose-jdk`, the `toolchains` setting). Built: the kind's `follows_pin` is
    false, as the .NET SDK's, so `workspace/toolchains.rs`' `applied` gives nothing unchosen and
    runs, tests, debugging and the build tools' rows start with the user's own environment,
    as before the kind. The item and the selector still show the detected JDK (the pin's, else
    `JAVA_HOME`'s, `PATH`'s, SDKMAN's default, the newest), checked in the selector, and a pin
    nothing installed meets in the tooltip and as its row, as .NET's item shows the install
    it detected. Choosing the detected JDK writes its `toolchains` entry
    (`detected_runs_unchosen`), where Rust's and .NET's take it out: their detected toolchain
    runs anyway, the JDK's does not. JDT LS with nothing chosen: point 12. Was: the kind
    followed the pin and applied the detected JDK unchosen.
11. **Pins in this order**: the version managers' files (nearest folder first; `.sdkmanrc`,
    `.tool-versions`, `.java-version`) over the build files (Gradle's toolchain, then Maven's
    `release`). A version manager states what runs; a build file what the code compiles for.
12. **JDT LS runs on Java 21 or later whatever is chosen**: under an older choice its
    `JAVA_HOME` is the newest JDK found that runs it, and the chosen one is its runtime. With
    nothing chosen (point 10), after .NET's precedent (its servers keep the install of the
    `dotnet` on `PATH`), JDT LS is told no JDK and finds its own from the environment: it runs
    on the `java` a shell has (`JAVA_HOME`'s, else `PATH`'s), its default runtime and Gradle's
    JDK its own. Only where that one is older than 21, or there is none, its `JAVA_HOME` is the
    newest JDK found that runs it, and then the environment's JDK (where there is one) is told
    as its runtime and `java.import.gradle.java.home`, so the project builds against what a
    shell sees, not against the JDK WEEP moved the server onto.
13. **The item's words** "Java 21.0.13.1" and "Select Java JDK..." (Node's form), not Fleet's
    bare "Select JDK"; with no JDK "No Java JDK". The action `choose-jdk` is titled "Select
    JDK" (point 45).
14. **`java.terminal.addJavaToolchain` on by default** (Python's terminal key is): a new terminal
    gets the chosen JDK's `JAVA_HOME` and `bin`; with nothing chosen (point 10) nothing.
15. **Gradle's home from `PATH`** for a project with no wrapper, given to the offline import
    (rung 1 needed it by hand), chosen JDK or not.

Runs (rung 2, lane B):

16. **A run adds nothing for the network**: no `--offline`, no `-o`, no `--no-daemon`; a Gradle
    run leaves its daemon running as the user's shell does. Now half of the one network rule
    ("The network"), and checked in code.
17. **A run icon on a class the build does not name runs through an init script of WEEP's
    own** (a `JavaExec` task `<Class>.main` on the source set's class path), in Fleet's
    `initScripts` field; the alternative is no icon there.
18. **`maven-run` is `compile exec:java`** with `--projects` alone, no `--also-make`.
19. **No `--enable-preview` added** for a compact source file on Java 21 to 24.
20. **The `run_types` on the `java` row only** (a pack names a type once); a Kotlin file brings
    them through the shared kind.

Tests (rung 3, lane C):

21. **Gradle's test tasks run every time from the Tests tool** (the init script's
    `upToDateWhen { false }` and no cached result), and a `--tests` filter may match nothing
    in a project (`failOnNoMatchingTests = false`). The alternative is IDEA's
    `cleanTest`-style task before `test` or Gradle's `--rerun`.
22. **Every followed Gradle test run gets `--console=plain` and `--continue`**, so one
    project's failures do not stop another's.
23. **A test's rows**: under its test task (Gradle) or module (Maven), its outermost class,
    nested classes and a parameterized test's invocations as groups, the display name where
    the run gives one; passed tests shown (IDEA's Gradle route hides them by default; the
    common tree shows all).
24. **Coverage needs no edit of the build files**: Gradle's own `jacoco` plugin applied by the
    init script (its agent from the project's repositories), Maven's JaCoCo plugin by its full
    pinned name `0.8.14` with `-Dmaven.test.failure.ignore=true`. Both may fetch on the user's
    click. IDEA's own route (its agent on a JVM it starts) is decision 4's no.
25. **Maven runs followed**: `test`, `verify`, `integration-test` and Surefire's and Failsafe's
    goals; `package`, `install` and `deploy` stay in a run tab though they run tests.
26. **A Maven gutter row runs from the reactor's top** with `-pl <module> -am` (a module run
    alone in its folder fails when it needs a sibling not installed).

Debugging (rung 4, lane D):

27. **The pinned jar is java-debug 0.53.1 from Maven Central**, the newest release there (its
    SHA-1 file matched); nixpkgs' 0.53.2 is on neither Maven Central nor GitHub's releases
    (which carry no files). The alternative is Open VSX's `vscjava.vscode-java-debug-0.59.0.vsix`
    (3.5 MB, the extension whole, unpacked as a zip; it holds 0.53.2), a registry that may
    rebuild a publisher's extension. Both were tested (the live test against each jar).
    java-debug is **EPL-1.0** (the plan first said MIT; corrected in "Sources").
28. **The user's own jar is looked for in VS Code's extension folders only** (`~/.vscode`,
    `.vscode-insiders`, `.vscode-oss`, `.vscode-server`); a key naming a jar (such as VS
    Code's `java.jdt.ls.bundles`) is not read. On NixOS the extension sits in the store where
    nothing finds it, so the click's install is the route there.
29. **`java.debugger.reloadClassesAfterCompilation` is off unless set** (IDEA asks in a dialog
    by default; WEEP has none): with it off, the console says once a session that classes were
    compiled and `debug/reload-changed-classes` puts them in.
30. **Kotlin gets no adapter** (the Kotlin check, "Rung 4: debug"): Kotlin's row stays at rung
    3's tools, and its tests' and mains' Debug is not offered.
31. **WEEP's own `weep.jvm-attach`** (Fleet has no JVM attach form): `host` (default
    `localhost`), `port`, `projectName`.
32. **A Gradle row is debugged only with a `run`, a `Test` or a `<Class>.main` task, a Maven
    row only with a phase that runs Surefire** (`--debug-jvm`, `-Dmaven.surefire.debug`, both
    on port 5005, as the build tools choose); a Maven main class is a `maven-run` row, launched
    by java-debug, not `mvn exec:java` (which runs in Maven's own JVM).

The build tools (rung 5, lane E):

33. **A row may name two build tools** (`more_build_tools`, a field of WEEP's pack format, and
    a build tool claimed once a pack): the table's one tool a row could not hold decision 6.
    The alternative, one build tool "jvm" over both, is the option decision 6 turned down.
34. **Tasks before Gradle is asked are the plugins'**, read from the scripts' text; Gradle's own
    list only on "Reload project", through an init script of WEEP's (in WEEP's cache, two
    tasks of its own, nothing of the build changed). The alternative, `gradle tasks --all` read
    as text, prints no folder per project and is slower to read.
35. **"Reload project" and "Download dependencies" may go online** (the user's click), where
    decision 6 had the listing run offline; neither passes `--offline` or `-o`. Maven's "Reload
    project" is `mvn validate`, its "Download dependencies" `mvn dependency:go-offline`;
    Gradle's are the init script's `weepTasks` and `weepResolve`.
36. **Fleet's `maven.home` and `maven.user.settings`** ("Additional …" lists in Fleet): the
    first entry is used, from the workspace's settings over the user's, as every build tool's
    choice is read. A workspace's file can so name the Maven that runs, as its `mvnw` can.
    Since the join the same two reach a `maven` and a `maven-run` row's own line (point 42).
37. **Maven Central only, and strictly**: `mavenLocal()`, `gradlePluginPortal()` in a build's
    `repositories` (not `pluginManagement`'s) and a `settings.xml` mirror stop a file's
    lookups, so that no private coordinate reaches Central. Google's repository does not.
38. **The tool's words and icons**: "Gradle" under the Groovy file icon, "Maven" under the Java
    file icon, the tui glyphs `▲` and `▼`; WEEP has no drawing of Gradle's or Maven's own
    (Fleet's are not taken).

The join:

39. **One wrapper rule, lane E's** (`weep_run::jvm::program`): the project's `gradlew` or
    `mvnw` only once its distribution is downloaded, else the Gradle or Maven of the machine
    (Maven: Fleet's `maven.home` first, then `PATH`), else the wrapper all the same, the build
    tool's tree naming the download's host before the click. For runs, tests, a debug
    session's build, coverage and the trees' rows alike. The alternative is lane B's, **the
    wrapper always**, as a shell user types `./gradlew`: the project's pinned Gradle version
    is then always the one that builds, at the price of a download of some 130 MB on the
    first click with nothing said. What the rule built costs: with a wrapper not yet
    downloaded and another Gradle on `PATH`, the build runs on **`PATH`'s version, not the
    project's**, until the user runs the wrapper once (in a terminal, or by taking `gradle`
    off `PATH`); a project that needs its pinned version may fail to build meanwhile, and
    nothing in the run tab says why. **R**: keep E's rule but say it: a line in the run tab
    or the tree ("gradle 8.14 from PATH; this project's wrapper asks for 8.7, not yet
    downloaded") and a tree action "Download the wrapper's Gradle" that runs the wrapper
    once. **Decided by the owner on 2026-12-22: the rule kept, said, with the action; built.**
    The words (`program::passed_over`): "gradle from PATH; this project's wrapper asks for
    Gradle 8.7, not yet downloaded" (Maven's "mvn from PATH" or "mvn from maven.home
    (<its mvn>)", "… asks for Maven 3.9.9 …"); the version is read from the wrapper's
    properties file, `PATH`'s is not known (no process is started to learn it) and is left
    out; without a readable version "… this project's wrapper's Gradle is not yet
    downloaded". Said under the command line of every start the rule chose the machine's
    program for (`weep_run::jvm::wrapper_notice`, through the app's one seam
    `pack::start_notice`): a run tab's step of a `gradle`, `maven` or `maven-run` row (the
    trees' rows and the run icons' included) as a row of WEEP's words, as a chain's end is
    said, with "(the build tool's “Download the wrapper's Gradle” downloads it)"; the
    Tests tool's console; a debug session's build in its run tab; and the Coverage tool's
    status line after "through Gradle's JaCoCo", or after its error. A `command` row the user
    typed `gradle` into says nothing (the rule did not choose it). The build tool's tree
    says the same words under the tree while it holds, and the root project's row (Maven:
    the reactor's) offers **"Download the wrapper's Gradle"** / **"Download the wrapper's
    Maven"** (the row's action `download-wrapper`) while a wrapper is there and its
    distribution is not downloaded, also where no `gradle` is on `PATH` and any click would
    download it. The action is a `command` row of the wrapper itself (`gradlew --version`,
    `mvnw --version`, through `sh` where the script lost its mode), in a run tab, on the
    user's click: the user's network, nothing of the servers' guard, no `--offline`. When it
    ends the projects are read again (`reads_again_after`), and with the distribution there
    the rule takes the wrapper: the words and the action go. Not seen on screen.
40. **The servers' Gradle daemons are listed in WEEP's cache** (`gradle-daemons/`, through
    `-Dorg.gradle.daemon.registry.base` in the guarded `JAVA_TOOL_OPTIONS`), because a
    user's run reused a guarded daemon and could resolve no host ("The network"). The price:
    a server's import and the user's builds never share a daemon (one more JVM of some 300 MB
    while both are alive), and the daemons' logs sit in WEEP's cache. The alternative, a
    Gradle user home of WEEP's own for the servers, would also split the dependency cache,
    and the offline import would find nothing the user downloaded.
41. **The servers' daemons are not stopped when WEEP ends**: Gradle's own idle time (three
    hours) ends them, as before the join. (Seen in the join's test: JDT LS' shutdown stopped
    its daemon; a killed server's would stay.)
42. **Fleet's Maven keys reach every Maven line through a table per workspace**
    (`program::set_maven`, told at each settings change): a `maven` or `maven-run` row gets
    `-s <maven.user.settings>` unless its own `args` name a settings file, and
    `maven.home`'s `mvn` by the one rule.
43. **A debugged Gradle or Maven row is the row's own line** with the switch put in
    (`--debug-jvm` after the first task that runs a JVM, `-Dmaven.surefire.debug` at the
    end), so the wrapper rule, Fleet's Maven keys and the row's variables hold for it too.
44. **`gradle.autoImportOnSave` off means JDT LS' `updateBuildConfiguration` `disabled`**
    for Gradle and Maven alike (JDT LS has one key for both; Fleet's is named for Gradle),
    unless the user's own `weep.jdtls.configuration.updateBuildConfiguration` says which.
    With it off a changed build file is imported at the next "Reload project" or restart.
45. **`choose-jdk` is bound** as "Select JDK" (the words of Fleet's status item), with no
    chord, offered where a Java or Kotlin file is; it opens the JDK's selector whatever file
    is in front.
46. **JDT LS is told to import again** (`java/projectConfigurationUpdate` for the root's
    build file) when a tree's "Reload project" or "Download dependencies" ends; still
    offline, so it finds what the click fetched.
47. **A `java <file>.java` step's `javac` lines reach Problems** under the source `javac`
    (a third reader beside the build tools' `gradle` and `maven`).
48. **A Kotlin `main`'s run tab shows Kotlin's icon** by the class's name (`…Kt`), the row's
    type being Java's; a file class renamed with `@JvmName` shows Java's. The Run popup's
    rows keep the type's icon.
49. **The real Maven Central test** (`WEEP_MAVEN_ONLINE=1`): its user agent is
    `weep/<version>`, the project's name, which the join's rules kept from an outside
    service, so the join did not run it. The owner said the agent stands (2026-12-22); the
    test then ran against repo.maven.apache.org and passed.

The owner on 2026-12-22: points 1 (the Kotlin server), 3 (imports by default, offline), 27
(java-debug 0.53.1 from Maven Central) and 36 (a workspace's `maven.home`) stand as built;
10 and 39 were decided and built as their points say.

## The list of what will be missing

What IDEA has and WEEP's pack will not, grouped by why. Each line: what it is, then what WEEP
has instead, if anything.

### A. Needs IDEA's engine (rule 3)

1. Most of the 941 Java inspections (data flow, nullability by `@Nullable` inference,
   probable bugs, performance, migration aids): Eclipse's compiler warnings (about 150
   settings) and JDT's clean-ups through JDT LS; the overlap is not counted.
2. The 316 Kotlin and 172 UAST inspections: the Kotlin server's diagnostics and quick fixes;
   ktlint's and detekt's rules where the project runs them.
3. Data flow analysis ("DFA Analysis" plugin: constant conditions, value ranges, "find cause"):
   none.
4. About 300 of the 484 intentions: JDT LS' assists (on the order of 100) and the Kotlin
   server's.
5. Java's wider refactorings (change signature with preview, type migration, extract
   superclass or delegate, replace inheritance with delegation, make static, invert boolean,
   safe delete across languages): JDT LS' rename, extract method, variable, constant, field
   and interface, inline, move, change signature (its own form), pull up.
6. Kotlin's refactorings (extract function to scope, introduce property or type alias, move
   declarations): the Kotlin server's rename, extract variable, safe delete.
7. Java to Kotlin conversion: none.
8. Structural search and replace: none.
9. Language injections driven by frameworks; regex and SQL in annotated strings: none at first.
10. Code vision as IDEA's (usages, inheritors, problems, the JDK status lens): JDT LS'
    references and implementations lenses.
11. The 108 live and 96 postfix templates: JDT LS' snippets and its postfix completions for
    Java; none for Kotlin.
12. Analyze: dependencies, cyclic dependencies, backward dependencies, the dependency matrix,
    data flow to and from here, stack trace analysis: a stack trace's lines as links (rung 6).
13. UML class diagrams: none.
14. Kotlin's K2 specifics: compiler plugins in the editor (all-open, no-arg, serialization,
    Parcelize, Power-assert), the compiler reference index, code migrations, "Configure Kotlin
    in project": whatever the Kotlin server does of them, unchecked.
15. Groovy as a language: 141 inspections, 152 intentions, Spock: text only.
16. Gradle's DSL completion in `build.gradle` and `build.gradle.kts`: text; versions' help
    behind a key (decision 8).
17. Javadoc rendered in the editor, quick documentation with external docs: hover's Javadoc.
18. Java's and Kotlin's exact formatter (317 and 188 code style options): Eclipse's formatter
    with its settings, google-java-format, ktfmt, ktlint.

### B. Needs JetBrains' own tools: nothing open does it

1. JPS, IDEA's own build, with its incremental compiler and the "IntelliJ IDEA" build-and-run
   route: the build tool's own build.
2. IDEA's runners and agents (`idea_rt`, `junit-rt`): the build tools' runs.
3. The debugger's memory view, object counts and retention paths (the memory agent): none.
4. Async stack traces and their capture points (the debugger agent): none.
5. Custom data renderers, collection and stream views in the variables: java-debug's own
   renderings (collections, maps, `toString`).
6. Kotlin's debugger: coroutine dumps and stacks, inline frames, Kotlin evaluation, smart step
   into for lambdas: line breakpoints and stepping through java-debug, if the check holds.
7. Kotlin/JS, Wasm and Native debugging: none.
8. Method breakpoints with wildcards, field watchpoints as IDEA's, collection breakpoints:
   java-debug's function and data breakpoints.
9. DFA-assisted debugging (values predicted ahead of the stop): none.
10. Hot swap as IDEA's (reload after compile, with its dialog): java-debug's hot code replace,
    behind Fleet's `java.debugger.reloadClassesAfterCompilation`.
11. The profiler (async-profiler's flame graphs, JFR snapshots, the live charts, heap dump
    analysis): none; `jcmd` and JFR files are the user's.
12. The decompiler (Fernflower) and the bytecode viewer: JDT LS' own decompiled class contents
    (it bundles a decompiler: recalled, to check at rung 6).
13. IntelliJ's coverage agent with per-test coverage and hit counts: JaCoCo's line and branch
    coverage.
14. Shared indexes and the JDK index: none needed.
15. The JDK download dialog (vendors' list, into `~/.jdks`): the install line (decision 7).
16. Kotlin scratch files with per-line results, the Kotlin notebook: none.
17. The Maven server's own import and its "Maven" tool window's profiles, repositories and
    dependency diagram: the tree of modules and phases, m2e's import inside JDT LS.

### C. Out by scope or by WEEP's rules

1. Spring (9 plugins), Jakarta EE, JPA, Hibernate, Flyway, Liquibase, Tomcat and TomEE (16),
   Quarkus, Micronaut, Ktor: paid in IDEA too; out.
2. Android: not in IDEA 2026.3 either.
3. Kotlin Multiplatform, Compose Multiplatform, Amper (decision 12).
4. The project model: modules, facets, libraries, the Project Structure dialog, `.idea`
   (rule 5).
5. The New Project wizard and the 82 file templates (rule 5): none.
6. Run configuration dialogs with their modal editors: `run.json`.
7. Application servers, Docker and remote JDKs as run targets: out.
8. JavaFX, Eclipse project import, Lombok's own plugin (JDT LS handles Lombok by its agent:
   recalled): out.
9. TestNG, Spock and Kotest as named frameworks in the Tests tool: they run through the build
   tool's test task as any test does; no gutter icons of their own at first.
10. A JDK, Gradle, Maven or a server downloaded unasked (rule 4).
11. Fleet's `jps-build`, `jps-run`, `jps-test` types and the `jps.*` keys: IntelliJ's own
    build.

### D. Waiting on a decision or a check

1. Kotlin's server at all (decision 2): the owner's word; and its diagnostics on a Gradle
   project, unchecked.
2. Kotlin debugging through java-debug: checked at rung 4 (method breakpoints stop, line
   breakpoints in `.kt` files do not); not given.
3. vscode-java-test for projects with no build tool: not run.
4. JDT LS installed on a click: a common seam (decision 9).
5. The Kotlin server on Gradle's Kotlin DSL scripts (decision 11).
6. Maven in IDEA: the probe's live lane did not reach it; the Maven tool's form is IDEA's by
   the help pages only.
7. An XML grammar for `pom.xml`: a pack of its own.
8. JDT LS' decompiled sources and its `jdt://` documents as read-only documents: rung 6.
9. Windows and macOS: every check here ran on Linux; `jdtls` needs Python 3 there too, and
   the guard's `NUL` on Windows is unchecked.

### The counts

| Group | Lines |
|---|---|
| A. Needs IDEA's engine | 18 |
| B. Needs JetBrains' own tools | 17 |
| C. Out by scope or rules | 11 |
| D. Waiting on a decision or a check | 9 |
| **All** | **55** |

### What WEEP keeps, for balance

For Java: the compiler's diagnostics with quick fixes, completion with imports, hover with
Javadoc, signature help, navigation, references, rename, both hierarchies, inlay hints, code
lenses, semantic tokens, JDT's refactorings and generators, organise imports, Eclipse's
formatter or google-java-format; Gradle and Maven projects imported; run, tests in the Tests
tool, coverage by JaCoCo, a debugger with conditional, hit-count, log, function, data and
exception breakpoints, evaluation, set value, step-in targets and hot code replace. For Kotlin:
what JetBrains' own server gives, on the user's install. For both: Fleet's colours, the JDK
chosen in the status bar, the build tools' trees and tasks.

## Rungs

Sizes as the roadmap's; the pack as a whole is XL.

| Rung | What | Open tool | Size | Needs from the common seams | State |
|---|---|---|---|---|---|
| 0 Text | Java, Kotlin (`.kt`), Kotlin scripts (`.kts`), Groovy (`build.gradle`, `Jenkinsfile`), `.properties`: highlighting on Fleet's keys, folds, symbols, brackets, comment marks, `complete-statement` for Java and Kotlin, Java's inheritance marks, icons | tree-sitter-java, -kotlin-ng, -groovy, -properties | M | A pack's rows; `weep-syntax`'s language table | **Built 2026-12-22** ("Rung 0: text") |
| 1 Smart | Decisions 1 and 2: JDT LS and `kotlin-lsp` rows, the network guard, the state folders, the settings | JDT LS 1.58.0, `kotlin-lsp` 271.4960.0 | M | `Server::network_key` (new), `state_folder_arg`, `init_settings_at`, `environment` | **Built 2026-12-22** ("Rung 1: the servers"); no install on a click; no JDT LS extras (its own notifications, `jdt://` documents) |
| 2 Run | Decision 7: the kind `jdk`, "Select JDK", `java.runtimes`; Fleet's `gradle`, `maven`, `maven-run` and `java-source-run` types; run icons on `public static void main`, Java 25's `void main()` and Kotlin's `fun main`; rows offered per build file | JDK's `release` file, `java <file>` (JEP 330 and 458), `gradle run`, `mvn exec:java` | L | `weep-toolchain::Kind`; `weep-run`'s types and `offered_runs`; `weep-syntax`'s `entry.rs`; the JDK handed into a server's settings (new: a kind's value at a settings pointer) | **Built 2026-12-22**: the JDK (lane A, "Rung 2: the JDK") and the runs (lane B, "Rung 2: run"); joined |
| 3 Test | Decision 4: `gradle test` with WEEP's init script, Maven's Surefire; one test and one class by filter; rerun failed; the gutter's icons; JaCoCo coverage | Gradle, Maven, JUnit XML, JaCoCo XML | L | The runner seam (`weep_run::testing::runner`); the coverage reader (a second format beside Go's and coverlet's) | **Built 2026-12-22** (lane C, "Rung 3: tests"); since the join its rows are Fleet's `gradle` and `maven` rows and Coverage is in the app for both |
| 4 Debug | Decision 3: java-debug through JDT LS; launch of a main class, of a test (the build tool's `--debug-jvm` and attach), attach by host and port; hot code replace; the Kotlin check | java-debug 0.53.2 (and 0.53.1) | L | **New: a DAP session whose address an LSP command gives** (`DebugPlan::Server`, `Configuration::address`), and server `bundles` in `initializationOptions`; `weep-dap`'s pinned install for one jar | **Built 2026-12-22** (lane D, "Rung 4: debug"); since the join Fleet's four types, the run icons and a single test reach java-debug; Kotlin not debugged (the check) |
| 5 Build | Decisions 6, 8, 10: the build tools `gradle` and `maven` (trees, tasks, phases, the lines of a failed build in Problems), "Reload project" and "Download dependencies" as clicks, `gradle.autoImportOnSave`, `maven.home`, `maven.user.settings`, Maven Central help | Gradle, Maven, `maven-metadata.xml` | L | The build tool's tool (`pack.rs`' seams), `TextLines` for `javac`'s and `kotlinc`'s lines, the lookups row; **new: a row's `more_build_tools`** | **Built 2026-12-22** (lane E, "Rung 5: build"); since the join the trees' rows are Fleet's `gradle` and `maven` rows and `gradle.autoImportOnSave` is read |
| 6 IDEA's own | Candidates, each small: a stack trace's lines as links; JDT LS' decompiled classes read-only; "Generate" as a list (JDT's source actions); JDT's `java.project.*` class path view; Javadoc preview; `.sdkmanrc` written by "Select JDK"; ktlint as a linter (the type hierarchy's subtypes tree is the common Hierarchy tool's, seen with JDT LS on 2026-12-24: "The type hierarchy and the marks, live") | | item by item | | Not started |

Each rung ends as the roadmap's "When a phase 2 milestone ends" asks.

## The lanes for rungs 2 to 5

The plan as written before the lanes ran; they ran on 2026-12-22 and were joined the same day
("The join", which also says where two lanes did meet in one file). Rungs 2 to 5 split into
five lanes; A goes first and alone for its common part, then B, C, D and E run side by side. Each lane's own files are new files; the shared ones are named so that
two lanes do not edit the same lines.

| Lane | Rung | Scope | Its own files (new) | Shared files it edits | Must not touch |
|---|---|---|---|---|---|
| **A `java-jdk`** (first) | 2, toolchain half | The kind `jdk`: discovery, the pins, the probe (`java -version`), "Select JDK", `java.runtimes`; the chosen JDK into JDT LS' settings and the launcher's `JAVA_HOME`; **the JDT LS install on a click if the owner wants it** (decision 9) | `crates/weep-toolchain/src/jdk/` | `weep-toolchain/src/lib.rs` (the kinds' list), `packs/jvm/languages.toml` (the `toolchain` lines), `weep-lsp/src/servers.rs` (the kind's value into settings), `workspace/toolchains.rs` (words only) | `weep-run`, `weep-dap`, the build tool's tool |
| **B `java-run`** | 2, run half | Fleet's four types, entry points, offered rows | `crates/weep-run/src/jvm.rs`, `crates/weep-syntax/src/jvm_entry.rs` | `weep-run/src/lib.rs` and `config.rs` (the types' table), `weep-syntax/src/entry.rs` (two arms), `packs/jvm/languages.toml` (`run_types`), `crates/weep/src/pack.rs` (`offered_runs`' arm) | The test readers, `weep-dap` |
| **C `java-test`** | 3 | The two readers, the init script, filters, gutter icons, JaCoCo | `crates/weep-run/src/testing/gradle.rs`, `testing/surefire.rs`, `testing/jacoco.rs`, `crates/weep-syntax/src/jvm_tests.rs` | `weep-run/src/testing/mod.rs` (the runners' table), `packs/jvm/languages.toml` (`test_runners`), `pack.rs` (the test rows' arm) | `weep-run/src/jvm.rs` (B's: it calls B's command builders once B lands, until then its own stand-in in its test module) |
| **D `java-debug`** | 4 | java-debug through JDT LS, its install, attach, hot code replace, the Kotlin check | `crates/weep-dap/src/jvm.rs`, `crates/weep/src/workspace/debug_jvm.rs`, `crates/weep-lsp/src/jdt.rs` (the plugin's commands) | `weep-dap/src/install.rs` (one pinned jar), `weep-lang` (a row's `bundles`), `weep-lsp/src/servers.rs` (bundles into `initializationOptions`), `packs/jvm/languages.toml` (`adapter`), `pack.rs` (`debug_start`'s arm) | The Tests tool, the build tool's tool |
| **E `java-build`** | 5 | The two build tools, their trees and clicks, Maven Central help, the keys | `crates/weep-gradle/`, `crates/weep-maven/` (as `weep-gomod`) | `Cargo.toml` (the members), `packs/jvm/languages.toml` (`build_tool`, `manifests`), `weep-cargo/src/build.rs` (`TextLines`' patterns), `pack.rs` (the build tool's arms), the lookups row | `weep-run` beyond reading rows |

What each needs installed: a JDK 21, Gradle and Maven for B, C and E; JDT LS and the java-debug
jar for D; all are in nixpkgs but the jar, which is inside
`vscode-extensions.vscjava.vscode-java-debug`.

Traps, for every lane:

- **A JVM's home is not `HOME`.** Tests set `-Duser.home` through `JAVA_TOOL_OPTIONS` (and
  `MAVEN_OPTS` for `mvn`), `GRADLE_USER_HOME`, and Maven's `-Dmaven.repo.local`; else `~/.m2`,
  `~/.gradle` and `~/.eclipse` of the user's real home are written ("Environment notes").
- **A Gradle daemon outlives its client** (three hours idle). Tests run Gradle with
  `--no-daemon` or stop their daemon (`gradle --stop` under the same `GRADLE_USER_HOME`); the
  app stops the daemons of servers it stops.
- **Tests need dependencies.** A JUnit test project needs JUnit's jars: a test that would fetch
  is gated behind an environment variable, as the web pack's `WEEP_TEST_NODE` tests are, and
  the offline tests use projects with no dependency.
- **`packs/jvm/languages.toml` is edited by every lane**: each adds whole lines on its own row
  field (`toolchain`, `run_types`, `test_runners`, `adapter`, `build_tool`), so merges are
  line merges; lane A lands first.
- **`pack.rs`** is the one app file all touch: one arm each, in the seams the Go pack made.
- The colours' test (`tests/jvm.rs`) asserts Fleet's measured runs: a lane that changes a query
  re-runs it.
- JDT LS takes 5 to 10 seconds to start and a Gradle import a daemon's start more; live tests
  wait up to four minutes.

Rung 6 is one lane of small items after the join.

## What makes the tools show

Rule 4, for this pack exactly.

- **Nothing shows** until a file of a row is in the workspace: the icons, the status bar's
  language. A build file alone (`build.gradle`, `settings.gradle.kts`, `pom.xml`,
  `gradle.properties`) makes its own text row present and nothing else: no server, no
  toolchain item, no build tool's tool (from rung 5: the tool shows with a `.java` or `.kt`
  file beside the build file, as `go.mod` alone brings nothing).
- **No server before Smart Mode**, and then only with a `.java` (JDT LS) or `.kt` (the Kotlin
  server) file open. A `.kts` script, a Groovy file and a `.properties` file start nothing.
- **A server that is missing** is said once with its install line; nothing is fetched.

How a JDT LS workspace import and a Gradle daemon are kept from the network until the user
acts (all observed, under `strace`, JDT LS 1.58.0):

1. **The JVM resolves no host name.** The row's environment `jvm` adds
   `-Djdk.net.hosts.file=/dev/null` (`NUL` on Windows) to `JAVA_TOOL_OPTIONS`, which every JVM
   reads at its start: the server's own, and the Gradle daemon the server starts, which
   inherits the variable. With an empty hosts file a name lookup fails at once
   (`UnknownHostException`), so no connection is opened; `localhost` and addresses still work,
   which the daemon's loopback socket needs. Without it JDT LS opens a connection to
   `services.gradle.org` at every start, in a folder with no build file, with both imports
   switched off: Buildship fetches the list of Gradle's versions, and neither a setting, nor
   the JVM's proxy properties, nor a seeded cache stopped it. The Kotlin server fetches a
   table of regions the same way; the guard stops that too.
2. **The imports are told to stay offline**: `java.import.gradle.offline.enabled` and
   `java.import.maven.offline.enabled` true, `java.maven.downloadSources`,
   `java.eclipse.downloadSources` and `java.maven.updateSnapshots` false. These are the row's
   defaults under `weep.jdtls.*`, and each is the user's alone (`servers::USER_ONLY`): a
   workspace's settings file cannot turn a download on, nor name the Gradle home, Gradle's
   arguments or its JVM's, the runtimes, or the server's own VM arguments.
3. **A Gradle wrapper whose distribution is not downloaded** cannot be fetched (guard 1): the
   import fails and says so. With no wrapper Buildship would fetch a Gradle of its own choice:
   rung 2 hands it the Gradle found on `PATH` (`java.import.gradle.home`); until then such a
   project gets help within its own sources only.
4. **What the user does to open the network**: `"weep.jvm.network": true` in the user's own
   settings (`Server::network_key`; never read from a workspace's file) starts the servers
   without guard 1, and the user's own `weep.jdtls.import.gradle.offline.enabled: false` (and
   Maven's) lifts guard 2. From rung 5 the build tool's "Download dependencies" click runs the
   build tool itself, as the user's act (decision 10), and the offline import then finds what
   it fetched: the usual path needs neither key.

**Where the servers write** (observed): JDT LS' workspace (`-data`) and the Kotlin server's
state (`--system-path`) are folders of WEEP's cache, one per server and root
(`server-state/<row>/<name>-<hash>`). JDT LS' Eclipse files stay there too
(`-Djava.import.generatesMetadataFilesAtProjectRoot=false`, a system property: the setting of
that name is not read from LSP). A Gradle import still leaves Gradle's `.gradle/` and JDT's
`bin/` in the project, a Maven import `target/`. The Kotlin server also writes under the
user's `~/.cache/JetBrains` and `~/.config/JetBrains`. A folder with no build file is left
untouched by both.

## The network

**The one rule** (decision 10, made one at the join): **what WEEP starts by itself can fetch
nothing; what the user clicks runs as the user's shell would.**

- *By itself* are the two servers and whatever they start: JDT LS' imports, the Gradle daemons
  of its Tooling API, the Kotlin server's imports. Their JVMs get the `jvm` environment
  (`weep_toolchain::jvm`): `-Djdk.net.hosts.file=<the null file>` in `JAVA_TOOL_OPTIONS`, which
  a child JVM and a daemon inherit, so no host name resolves; JDT LS' imports are also set
  offline. `weep.jvm.network` in the user's own settings lifts it.
- *A click* is a run, a test, a coverage run, a debug session, a row of a build tool's tree,
  "Reload project" and "Download dependencies". Their lines get nothing of the guard: no
  `JAVA_TOOL_OPTIONS` of WEEP's, no `--offline`, no `-o`, no `--no-daemon` (`weep-run`'s
  `jvm::tests::a_click_adds_nothing_of_the_servers_guard`). A debugged program is launched by
  java-debug inside the guarded JDT LS, but with the user's own environment as its own
  (`debug_jvm.rs`), so it resolves hosts.
- **The daemons are kept apart.** A Gradle daemon keeps the JVM options it was started with,
  and Gradle hands a build to any idle daemon it finds compatible. The join found, with
  Gradle 8.14.4, that a daemon started under the guard served a later build started without
  it (the same pid, `jdk.net.hosts.file` still set, no host resolving): a user's `gradle run`
  after a server's import would have failed to resolve its repositories. So the guarded
  JVMs also get `-Dorg.gradle.daemon.registry.base=<WEEP's cache>/gradle-daemons`
  (`set_daemon_registry`): the servers' daemons are listed there, the user's in the Gradle
  user home, and neither finds the other's (tried both ways: two daemons, the user's without
  the option; `weep-lsp`'s live import test finds `registry.bin` in the cache and no
  `daemon` folder in the Gradle home). A cache path with white space or a quote in it is
  written quoted, as the JVM reads `JAVA_TOOL_OPTIONS` ("The leftovers, 2026-12-24").
- **Which program** a click starts is one rule too (`weep_run::jvm::program`, "The join"),
  said where it passes over a wrapper not downloaded, and "Download the wrapper's Gradle"
  (or Maven's) is a click of its own ("For the owner", 39).

| What goes out | When | WEEP's guard |
|---|---|---|
| The list of Gradle's versions (`services.gradle.org/versions/all`) | JDT LS' every start | The `jvm` environment: no host resolves. Tested: the server's log holds `UnknownHostException: services.gradle.org` |
| A Gradle distribution (`services.gradle.org/distributions`, then GitHub's release assets) | A Gradle import of a project whose wrapper names a version not yet downloaded, or with no wrapper | The same; the import fails and is said |
| Gradle plugins and dependencies (`plugins.gradle.org`, `repo.maven.apache.org`, the build file's own repositories), sources too | A Gradle import, a build, a test run | The import: offline setting and the guard. The user's own runs: the user's network (decision 10) |
| Maven plugins and dependencies | A Maven import (inside JDT LS' JVM), a build | The import: offline setting and the guard. The user's own runs: the user's network |
| JetBrains' table of regions (a CloudFront address), then whatever the Kotlin server's imports fetch | The Kotlin server's start | The `jvm` environment (observed: no connection but the loopback's); its telemetry is off by its own default (`--data-sharing none`) |
| Gradle's build scans, a build's own tasks | Only what the project's build does on the user's click | None: the user's act |
| Maven Central's `maven-metadata.xml` (rung 5's help) | A build file open with `weep.maven.registryLookups` true in the user's own settings | Off by default; decision 8's exclusions |
| A JDK | Never by WEEP | Gradle's own toolchain download (`foojay`) is the build's, on the user's click; under the import it is stopped by the guard |
| The java-debug jar (rung 4) | The user's click | Pinned, size and SHA-256 |
| A wrapper's Gradle or Maven distribution (`services.gradle.org`, `repo.maven.apache.org`, or the host its properties file names) | A click on a run, test or tree row of a project whose wrapper's distribution is not downloaded, **with no `gradle` (or `mvn`, or Fleet's `maven.home`) on the machine**; or a click on the tree's "Download the wrapper's Gradle" / "… Maven" (decision 39) | The user's act; the build tool's tree names the host before the click. With one on the machine it runs and nothing is fetched, and that is said ("gradle from PATH; this project's wrapper asks for Gradle 8.7, not yet downloaded") |
| JaCoCo's agent and report task (the project's repositories), Maven's JaCoCo plugin 0.8.14 (Central) | Run with Coverage, where not yet in the local caches | The user's act |

No test reaches the network: the live tests run under the guard or `--offline` with projects
that need nothing outside them, and the join ran each of them in a network namespace with
only a loopback (`unshare -rn`). The one test that would, `weep-maven`'s
`the_real_central_answers` behind `WEEP_MAVEN_ONLINE=1`, was not run ("For the owner", 49).

## Environment notes

- **A JVM takes `user.home` from the system's account, not from `HOME`.** Maven's `~/.m2`,
  Eclipse's `~/.eclipse` and Java's `~/.java` follow it. During the probe, before this was
  seen, runs wrote into the owner's real home: `~/.m2/repository` (created 2026-12-22 09:40;
  98 MB: IDEA's own JPS Kotlin distribution from the live lane and one `mvn test` of this
  lane), `~/IdeaProjects/IdeaHome` (empty, IDEA's first start),
  `~/.eclipse/592496987_linux_gtk_x86_64` (15 MB, JDT LS' configuration area for the nix
  store's install). They were left in place for the owner to remove or keep; every later run
  and every test sets `-Duser.home`.
- **JDT LS' launcher** is a Python script: it needs `python3` and a `java` 21 or later
  (`JAVA_HOME`, else `PATH`); nixpkgs' wraps both in.
- **`JAVA_TOOL_OPTIONS`** makes every JVM print "Picked up JAVA_TOOL_OPTIONS: ..." on standard
  error: harmless for a server on standard output; a run's console would show it, which is why
  the guard is on the servers' rows and not on runs.
- The Kotlin server's archive unpacks to 1.2 GB and its launcher ran on NixOS as shipped.
- The scratch tools of this lane (a small LSP client under `strace` in bubblewrap, the Gradle
  init scripts) are described here and not kept in the repository; the Gradle test listener is
  eight lines and is rung 3's to write again.

## Rung 0: text

Built 2026-12-22 (`lane/java0`).

- **Pack** `packs/jvm` ("Java and Kotlin"), bundled, the thirteenth; rows `java`, `kotlin`,
  `kotlinscript`, `groovy`, `java-properties`. Fleet's names in the status bar, as seen: "Java",
  "Kotlin", "Kotlin Script", "Groovy", "Properties". `pom.xml` has no row (decision 11).
- **Grammars**: tree-sitter-java 0.23.5 and tree-sitter-properties 0.3.0 from crates.io;
  tree-sitter-kotlin-ng 1.1.0 and murtaza64's tree-sitter-groovy vendored compact
  (`crates/tree-sitter-kotlin-ng`, `crates/tree-sitter-groovy`: `parser.c` gzipped, the tables
  packed as the C# grammar's are; Kotlin's static library 2.3 MB against 3.5 MB as published,
  its tree the same). crates.io's `tree-sitter-groovy` 0.1.2 was tried first and dropped: it
  does not read Gradle's scripts (`task hello(type: Exec)`, GString templates).
- **Colours** on Fleet's keys, measured: `tests/jvm.rs` checks every run of colour Fleet
  painted in five files (803 runs, read off the probe's shots) against what WEEP paints, with
  each difference named in the test:
  - a doc comment's tag (`@param`) and a `TODO` in a comment keep the comment's colour (as in
    every language of WEEP so far);
  - Kotlin: `catch` and `finally` are keywords (Fleet leaves them the text's colour); a label's
    `@` is not `metadata`; a short template `$name` is the string's (the grammar's reading);
    a script's top-level `val` is a property's;
  - Groovy: a call used as a command's argument (`testImplementation platform(...)`) is not
    painted as a call; a number Fleet missed is a number;
  - `.properties`: a `!` comment, a key before `:` and an escaped space in a key are painted
    as the format has them (Fleet knows `#` and `=` only).
- **Symbols**: Java's types (a record with its components in its signature), methods,
  constructors, fields, constants and enum constants; a compact source file's top-level method is a function. Kotlin's classes,
  interfaces, objects, type aliases, functions, properties, enum entries. A `.properties`
  file's keys. None for Groovy.
- **Folds** by brackets and block comments in all three languages; Kotlin's `when`.
- **Relations** (the gutter's inheritance marks) for Java: `extends`, `implements`.
  None for Kotlin yet (2026-12-24: its server prepares a type and answers supertypes, but
  no subtypes and no implementations on a folder with no build file, so the marks
  would have nothing below to show; "The type hierarchy and the marks, live").
- **`complete-statement`**: Java in C#'s form (a statement its `;`, a head its braces, an
  interface's method its `;`, an annotation's line nothing); Kotlin in Go's (a head its
  braces, no terminator).
- **Syntax errors** are not problems for any of the four (the owner's list, 6).
- **Icons**: WEEP's own outlines `weep/file-java`, `weep/file-kotlin`, `weep/file-groovy`
  (Fleet's `file-types/java.svg`, `kotlin.svg`, `gradle.svg` are its drawings and were not
  taken); `.properties` takes expui's. In the `tui` skin: `J` (blue), `K` (red), `G` (green).
- Tested: `cargo test -p weep-syntax` (the lib's 120 and `tests/jvm.rs`' 11), `-p weep-lang`,
  `-p weep-pack`, `-p weep` (996).
- **Seen** on a screen at scale 2 (`xprobe.py`): in the `fleet` skin (display 410) a Java and
  a Kotlin file's colours, the tree's icons, the status bar's "Java" and the Smart Mode card
  for a missing server with its install line; in the `tui` skin (display 411) the Kotlin file,
  the glyphs and the card.

## Rung 1: the servers

Built 2026-12-22 (`lane/java0`), tested against JDT LS 1.58.0 on OpenJDK 21.0.13 with Gradle
8.14.4, and against `kotlin-lsp` 271.4960.0.

- **Rows** (`packs/jvm/languages.toml`): `jdtls` on `java`, `kotlin-lsp` on `kotlin`; none on
  `kotlinscript`, `groovy`, `java-properties`.
- **`jdtls`**: the program `jdtls` with
  `--jvm-arg=-Djava.import.generatesMetadataFilesAtProjectRoot=false`; its workspace by
  `-data` in WEEP's cache (`state_folder_arg`); settings `weep.jdtls.*` as the section `java`,
  sent at the start under `initializationOptions.settings` and pushed; the defaults of "What
  makes the tools show", 2; the environment `jvm`; the install line only.
- **`kotlin-lsp`**: the programs `kotlin-lsp` and `intellij-server`, each with `--stdio`; its
  state by `--system-path`; the environment `jvm`; no settings; the install line only.
- **Common code** (three small additions): `weep_toolchain::jvm` (the environment `jvm` and
  `jvm.online`: `JAVA_TOOL_OPTIONS` with or without the guard, the user's own options kept);
  `weep_lang::Server::network_key` (a row's key of the user's own settings that swaps the
  row's environment for `<name>.online`; read in `servers::find_for_user`, claimed by the pack
  as its other keys are); thirteen `USER_ONLY` rows for `weep.jdtls`.
- **Tests** (`crates/weep-lsp/src/jvm.rs`, skipped with a message without the tools, every
  JVM's home in the temporary folder):
  - the rows and their defaults; a workspace's settings cannot turn a download on;
  - JDT LS on a folder with no build file: the type error, completion, hover, definition,
    references, rename; its state in the cache, nothing written beside the file, and its log
    showing the request to `services.gradle.org` stopped;
  - JDT LS importing a Gradle project offline with the machine's Gradle: one file's use of
    another's class resolves; no `.project`, `.classpath`, `.settings` in the project;
  - the Kotlin server: hover, definition, completion; its state in the cache, the project
    untouched.
- **Seen** on a screen with `jdtls` on `PATH` (displays 412 `fleet` and 413 `tui`), a folder
  with one file: the type error underlined with its text beside the line and the count at the
  top right, the lenses ("0 references"), the parameter hints, the server's colours over the
  grammar's; the project folder left as it was. The Kotlin server was not started in the app
  (its tests are the library's).
- **The type hierarchy and the marks, live** (2026-12-24, `lane/hierarchy`; two more tests in
  `jvm.rs`). JDT LS 1.58.0 on an interface, an abstract class, a class below it and one beside:
  prepare, supertypes and subtypes at every level (`Object` is not among them), and on a
  method's name that method's hierarchy; the marks below (implemented, overridden) and above
  (implements, overrides). It registers `textDocument/implementation` after the handshake. The
  test found that a method of a class that itself inherits was never asked about as
  overridden; mended in `weep_syntax`. The Kotlin server on a folder with no build file: a type
  and its supertypes (`kotlin.Any` inside a jar, which no click opens), subtypes `[]` (still so
  90 seconds after the start) and implementations `null`; on an imported Gradle project it was
  not tried. Seen with JDT LS in both skins (displays 730 and 731): the marks, their tooltips
  and clicks in both directions, and the Hierarchy tool.
- **Known**: WEEP asks `textDocument/diagnostic` and JDT LS 1.58 answers an internal error
  (`UnsupportedOperationException`); its diagnostics are pushed and show, and nothing is told
  to the user. A row's way to not ask is not built.
- **Not run**: `tools/windows/cross.sh check` (it ends with 2 here: no source of rustc
  1.100.0 in the nix store); the guard's Windows form (`NUL`) is unchecked.
- **Not built**: an install on a click (decision 9); the JDK as a kind (rung 2), so JDT LS
  runs on the launcher's own `java` and a project with no Gradle wrapper needs
  `weep.jdtls.import.gradle.home` set by hand; JDT LS' own notifications (`language/status`,
  its progress is the standard one and shows) and its `jdt://` documents; the Kotlin server's
  pull diagnostics on a real Gradle project were not seen.

### The files JDT LS is told of (2026-12-24, `lane/jdt-go-watch`)

**Why.** JDT LS 1.58.0 watches no file by itself (no inotify watch), and until this lane WEEP
told it of none. A class another program wrote (git, a generator, a terminal) stayed unknown to
the open file that uses it, through edits and saves of that file, until the class itself was
opened. A build file fared the same, **one saved in WEEP too**: no server runs on a
`build.gradle`, so the import of decision 5 never happened, only "Reload project"'s.

**Built.** `watched_files = true` on the row `jdtls` (`docs/csharp.md`, "The files roslyn-ls
watches", has the common way and its cost). Offered the capability it registers ten watchers:
`**/*.java`, `**/src/**`, `**/*.gradle`, `**/*.gradle.kts`, `**/gradle.properties`,
`**/pom.xml`, Eclipse's `.project`, `.classpath` and `.settings/*.prefs`, and the root folder's
own deletion.

**Measured** with a small client that sends WEEP's capabilities and settings, a small project,
no network, one run each. The time is from the change to the open file's errors being right, the
notification sent at once; in the app WEEP's look comes first (0.1 to 1 s).

| Another program | Before | After | Processor time |
|---|---|---|---|
| creates, changes, renames or deletes a class (Gradle, Maven, a plain folder) | not in 25 s; a new class not after an edit or a save either | 0.55 to 0.75 s | 0.1 to 1.6 s |
| changes `build.gradle` (a source folder added) | not in 50 s | 4.7 s, one import | 18 s, Gradle's daemon with it; a later one 5 s |
| changes `build.gradle`, `settings.gradle` and `gradle.properties` together | not in 40 s | 4.1 s, one import | 23 s |
| breaks `build.gradle` | not in 25 s | 3.4 s, the error on the file | 14 s |
| changes `pom.xml` (the Java level) | not in 50 s | 0.65 s | 1 to 2 s |
| creates, changes, deletes 600 classes | not seen | 0.4 to 3.3 s, 2.6 to 2.9 s, 1.0 to 1.2 s | 3 to 9 s, 3 to 4 s, 1 to 2 s |

inotify watches: none, before and after.

**Looked for as losses:**

- **Imports.** An import runs the project's Gradle scripts (offline and under the network's
  guard), so since 2026-12-25 (the owner's choice) only the user starts one: a Gradle file
  **saved in WEEP** is imported by itself (Fleet's `gradle.autoImportOnSave`; off, it is not),
  one **another program changed** (a branch switched, a revert, a generator) is not told to JDT
  LS at all (`pack::waits_for_reload`: `*.gradle`, `*.gradle.kts`, `gradle.properties`). Reload
  Projects shows in the editor's corner instead; its click, and the Gradle tool's Refresh, send
  `java/projectConfigurationUpdate`, which imports the whole build, a part's file too, also with
  the setting off. Its ✕ leaves the change unimported until one of these, a save of a Gradle
  file or the server's next start, which imports as ever (decision 3). A `pom.xml` is still
  imported by itself. Before this the click read WEEP's own tree again and told JDT LS nothing.
- **An open file deleted and there again** (a branch switched and back) was a loss: told of the
  deletion JDT LS drops its copy, and no later edit of the file was heard. WEEP now closes and
  opens such a file anew on a server it told of the deletion (`watched.rs`, `came_back`; every
  server's). While the file is gone from the disk it has no errors or hover of JDT LS'.
- **Flicker**: none; the open file's errors came once a change. A save in WEEP, now told twice
  (`didSave` and the watched file), publishes once and costs no more (ten saves, 0.7 to 2.2 s
  of processor time either way).

**Tested** against the real server: `jdtls_follows_the_files_it_is_told_of` and
`jdtls_imports_a_changed_build_file_it_is_told_of` (`weep-lsp`); `came_back`'s unit test.

**Seen** in the app beside the build before the lane, `App.java` open, in the Fleet skin: a class
created, changed, renamed (told 0.1 to 1 s after, right 0.6 s later), `build.gradle` changed
outside, `App.java` deleted, back and typed in. In the tui skin: `build.gradle` saved in WEEP
(imported, 4.3 s after it was told), `git checkout` of a branch with 400 more classes and another
`build.gradle` (right after 3.2 s) and back (1.6 s), one import each. The same with
`gradle.autoImportOnSave` off: the classes followed, nothing imported. (Since 2026-12-25 an
outside change waits for the click; see "Imports" above.) The corner's Reload
Projects still shows for a build file changed outside: it reads WEEP's own tree again.

**Left.** The Kotlin server was not looked at. Not checked: a large project, Maven in the app,
Windows and macOS.

## Rung 2: the JDK

Built 2026-12-22 (`lane/java-jdk`, lane A: the toolchain half of rung 2), checked against
nixpkgs' OpenJDK 21.0.13.1 and 25.0.5.1, JDT LS 1.58.0 and Gradle 8.14.4. The rows
(`packs/jvm/languages.toml`): `toolchain = "jdk"` on `java`, `kotlin` and the `jdtls` server
row; not on `kotlinscript`, `groovy`, `java-properties` or `kotlin-lsp` (rule 4: a build file or a
script alone brings no JDK; the Kotlin server runs on its own bundled JDK whatever `JAVA_HOME`
says, read off its launcher).

**The kind `jdk`** (`weep_toolchain::jdk`, the sixth after Rust's, Node.js's, Python's, the .NET
SDK's and Go's). A toolchain is a **Java home**: a folder with `bin/java` and its `release` file
(or, without one, its runtime image `lib/modules` or an old `rt.jar`; `/usr` with its
`/usr/bin/java` is none).

- **Found from files**, nothing run (`discover`): `JAVA_HOME`; the `java` on `PATH`, links
  followed (a distribution's through `/etc/alternatives`; nixpkgs' package, whose `bin` is a
  link into `lib/openjdk/bin`, is read where its `release` file is, `lib/openjdk`; a version
  manager's shim is no home's and is passed over); SDKMAN's `candidates/java/*`
  (`$SDKMAN_DIR`), asdf's and mise's `installs/java/*` (`$ASDF_DATA_DIR`, `$MISE_DATA_DIR`,
  `$XDG_DATA_HOME/mise`), jenv's `versions/*`, IntelliJ's `~/.jdks/*`, Gradle's provisioned
  `jdks/*` (`$GRADLE_USER_HOME`; a folder holding one home, its older layout, read too); the
  platform's folders (`usual_folders`, each platform's in code and tested on Linux): Linux'
  `/usr/lib/jvm`, `/usr/lib64/jvm`, `/usr/java`, `/opt/java`, `/opt/jdk`; macOS'
  `/Library/Java/JavaVirtualMachines` and the user's, each JDK a bundle read at
  `Contents/Home`, and Homebrew's `openjdk*` kegs (`libexec/openjdk.jdk/Contents/Home`);
  Windows' `Program Files\{Java, Eclipse Adoptium, Zulu, Microsoft, Amazon Corretto, BellSoft,
  Semeru, OpenJDK}\*`; and Fleet's **`java.runtimes`** (the kind's list key: each entry a home,
  a bundle, a `bin` or a `java`). Each home once, by its real folder; newest first within a
  folder. The version and the vendor come from `release`'s `JAVA_VERSION` and `IMPLEMENTOR`
  (`N/A`, nixpkgs', names none); a home without `javac` is tagged `JRE`.
- **The pin** (`jdk::pin`): a version manager's file in the workspace's folder or one above it,
  the nearest first and in this order within a folder: `.sdkmanrc`'s `java=`, `.tool-versions`'
  `java` line (its first version), `.java-version`'s line; else the root's build file:
  Gradle's `JavaLanguageVersion.of(N)` or Kotlin's `jvmToolchain(N)` in `build.gradle.kts` or
  `build.gradle` (a commented line passed over), else `pom.xml`'s `maven.compiler.release`
  (one `${property}` of the file followed). Read as text, nothing evaluated.
- **Detected** (`detect`): shown, applied only once chosen (`follows_pin` false, as the .NET
  SDK's, though a bare `java` reads no pin: the owner's decision, point 10). A manager's name is its install of that name (`.sdkmanrc`'s `21.0.2-tem` is
  `candidates/java/21.0.2-tem`), else the JDK whose version starts with the name's version
  (`JAVA_HOME`'s, `PATH`'s, else the newest); Gradle's toolchain wants that release exactly;
  Maven's `release` that release or later (the default where it meets it, else the lowest
  release that does). With no pin: `JAVA_HOME`'s, else `PATH`'s, else SDKMAN's `current`, else
  the newest found. A pin nothing meets keeps the default running and is the discovery's
  **missing** (`22.0.1-tem`, `21`, `17 or later`), said in the item's tooltip and as the
  selector's row with its install line, never run: `sdk install java <name>` for SDKMAN's form,
  `asdf install java <name> (or mise install java@<name>)` for asdf's, else the platform's
  package (`sudo apt install openjdk-21-jdk (or your system's JDK 21 package)`, `brew install
  openjdk@21`, `winget install EclipseAdoptium.Temurin.21.JDK`). **WEEP downloads no JDK.**
- **The probe** runs only for a home without a `release` file: its `java -version` with the
  environment's JVM options taken away and a 5 s timeout (an estimate). Checked: the release
  file's version and `java -version`'s agree for both nixpkgs JDKs (the live test).
- **Chosen**: `JAVA_HOME` set to the home and its `bin` first on `PATH` for every process under
  the workspace (the resolver), a bare `java`, `javac`, `jar` its own; Fleet's
  **`java.terminal.addJavaToolchain`** ("Add workspace java runtime binaries to 'PATH'
  environment variable and set properly 'JAVA_HOME'") is the kind's terminal key, on unless the
  workspace's settings turn it off, so a new terminal gets the same. **With nothing chosen**
  (point 10, since 2026-12-22) nothing: the processes and a new terminal have the user's own
  environment. A choice of the detected JDK in the selector is written as any other.
- **The item and the selector** (every kind's, `workspace/toolchains.rs`): "Java 21.0.13.1",
  the tooltip and the add row "Select Java JDK..." and "Add Java JDK..." (Node's form with
  the kind's name and noun; Fleet's own item read "Select JDK" with nothing chosen, seen in
  rung 0's probe), a row per JDK "Java 21.0.5 (Eclipse Adoptium)" with its `java`'s path, "No
  Java JDK" with none found.

**JDT LS told the JDK** (`weep_lsp::servers::toolchain_settings`, the common seam the rung table
asked for: a server row of a toolchain kind gets what `weep_toolchain::settings_of` gives at
pointers into its own section, each only where the settings hold no value, so the user's own
keys win and a workspace's file cannot name one, `USER_ONLY`). The JDK's
(`jdk::server::settings`):

- `configuration.runtimes`: the chosen JDK as the one default runtime under its execution
  environment's name (`JavaSE-17`, `JavaSE-1.8` up to 8);
- `import.gradle.java.home`: the JDK a Gradle import runs Gradle on;
- with nothing chosen, neither (point 12): JDT LS takes the JVM it runs on, the environment's;
  only where WEEP had to move the server off that JVM (older than 21, or none) is the
  environment's JDK told in both (`jdk::server::server_jdk`);
- `import.gradle.home`, for a Gradle project with no wrapper
  (`gradle/wrapper/gradle-wrapper.properties`): `GRADLE_HOME` where it is a distribution, else
  the `gradle` on `PATH`'s, links followed to the folder whose `lib` has the launcher (nixpkgs'
  and Homebrew's `libexec`). This closes rung 1's by-hand `weep.jdtls.import.gradle.home`.

A choice restarts the servers (as every kind's); the settings are laid at the start and at
every settings change (through `import_paths`, which both the start and the change call).

**The server's own JVM** (`jdk::server::environment`, through the `jvm` environment at the
server's root): JDT LS runs on Java 21 or later, and its launcher refuses an older `JAVA_HOME`.
Under a chosen JDK older than 21 the server's `JAVA_HOME` is the newest JDK found that runs it;
the project's JDK still reaches it as its runtime. With nothing chosen the same holds of the
environment's JDK (`JAVA_HOME`'s where set, else `PATH`'s, `jdk::server::environment_jdk`):
older than 21, or a `JAVA_HOME` naming no home, or no `java` at all, and the server's
`JAVA_HOME` is the newest JDK found that runs it. nixpkgs' launcher names its own Java and
reads no `JAVA_HOME` at all.

- **Tested** (gpui-free): `weep-toolchain`'s `jdk::tests` (fixture trees of fake homes: every
  place, the platforms' layouts, links found once, shims passed over, every pin file and what
  it picks, the missing words and lines, the server's settings and JVM, the resolver and the
  terminal), and a live test against a real JDK (`WEEP_TEST_JDK` names its home, else the `java`
  on `PATH`'s; skipped without), run against OpenJDK 21.0.13.1 and 25.0.5.1; `weep-lsp`'s
  `servers::tests::jdtls_is_told_the_chosen_jdk`; `weep`'s
  `the_jdks_item_is_its_release_files_version_and_a_pin_is_said`; since point 10's decision
  `jdk::tests::with_no_jdk_chosen_a_java_server_finds_its_own` and `weep`'s
  `the_detected_jdk_is_shown_but_applied_only_when_chosen` (the JDK and the .NET SDK side by
  side: nothing applied unchosen, a choice applied, the item and the selector unchanged);
  `cargo test -p weep` (997),
  `-p weep-lsp` (218, its JVM tests with JDT LS 1.58.0 and `kotlin-lsp` 271.4960.0 on `PATH`),
  `-p weep-lang`, `-p weep-pack`; `tools/windows/cross.sh check --workspace --all-targets`
  (clean).
- **Seen** on a screen at scale 2 (`xprobe.py`), JDT LS 1.58.0 and Gradle 8.14.4 on `PATH`, every
  JVM's home and `GRADLE_USER_HOME` in a scratch folder, a scratch SDKMAN folder holding a link
  to OpenJDK 25: in the `fleet` skin (display 470) a Gradle project with no wrapper, its
  `App.java` using `Greeter` from the other file: the item "Java 21.0.13.1" (`PATH`'s), the
  tooltip "Select Java JDK...", the import run by `PATH`'s Gradle 8.14.4 (its daemon's log; the
  versions list still refused by the guard), no problem in the file, JDT LS' log "Setting
  …/openjdk as 'JavaSE-21' environment"; the selector with "Add Java JDK...", "Edit in
  settings.json", "Java 21.0.13.1" checked and "Java 25.0.5.1"; 25 chosen: the workspace's
  `.weep/settings.json` given its `toolchains` entry, the item "Java 25.0.5.1", JDT LS started
  again and told `JavaSE-25`. In the `tui` skin (display 471) a folder with `Hello.java` and an
  `.sdkmanrc` of `java=17.0.12-tem`: the segment ` Java 21.0.13.1 `, the box `Toolchains` with
  the two JDKs and the row "Java 17.0.12-tem", "not installed (.sdkmanrc)", whose choice says
  "17.0.12-tem is not installed: WEEP installs no toolchain. To install it: sdk install java
  17.0.12-tem". The Gradle daemons stopped after (`gradle --stop` under the scratch home);
  nothing written into the real home.
- **Left** (for the owner, and the next lanes):
  - Fleet's `choose-jdk`: bound at the join ("Select JDK", `workspace/toolchains.rs`).
  - **The JDT LS install on a click** (decision 9): not built; the install line only, as the
    plan says until the owner wants it.
  - **The item with no JDK**: "No Java JDK" in WEEP's words; Fleet read "Select JDK".
  - **More pins**: mise's `mise.toml` (`[tools] java = …`), Gradle's toolchain in a
    subproject's or a convention plugin's script, Maven's `maven.compiler.source`/`target` and
    the compiler plugin's own `<release>` are not read; a vendor in a version manager's name
    (`-tem`) only matters through the install of that name.
  - **Gradle's own toolchain lookup** inside the import (a `languageVersion` the chosen JDK is
    not) finds what Gradle's own rules find; WEEP hands it no `org.gradle.java.installations.paths`.
  - **Runtimes**: JDT LS is told the chosen JDK alone, not every JDK found; a JDK newer than
    JDT LS knows (`JavaSE-26` for 1.58) is handed as it is, unchecked.
  - macOS' and Windows' layouts are in code and tested as data on Linux, not on those systems;
    the probe's `java -version` was run only on Linux.
  - weep-lsp's `jvm::jdtls_imports_a_gradle_project_offline` (rung 1's) skipped here, looking
    for a Gradle home with `bin/gradle`: since the join it finds nixpkgs' layout through
    `weep_toolchain::jdk::server::gradle_home_of` and runs.

## Rung 2: run

Built 2026-12-22 (`lane/java-run`, lane B: the run half of rung 2), checked against nixpkgs'
OpenJDK 21.0.13.1 and 25.0.5.1, Gradle 8.14.4, Maven 3.9.12 and Kotlin's Gradle plugin 2.1.21.
The row (`packs/jvm/languages.toml`): `run_types = ["gradle", "maven", "maven-run",
"java-source-run"]` on `java` alone, as a pack names a type once (`weep-pack`'s claims); a
Kotlin file makes them runnable too, its row being of the same kind `jdk` (`Present::runs_type`).

**Fleet's four types** (`weep_run::jvm`; the fields and their sentences from Fleet 1.48's
`documentation.yaml`, the gradle and maven plugins' and the JVM plugin's):

| Type | Fleet's fields | The line WEEP runs |
|---|---|---|
| `gradle` "Run Gradle tasks" | `tasks` (array), `args` ("Gradle command-line arguments"), `initScripts` ("temp file prefix" : "text script content") | `gradle --init-script <file>… <tasks> <args>`; each script written as it is (no variable expanded: its `$` is Groovy's) to `gradle-init/<prefix>-<hash>.gradle` in WEEP's cache folder, a file already right left alone |
| `maven` "Run Maven commands" | `tasks` ("Maven goals and phases to run"), `args` | `mvn <tasks> <args>` |
| `maven-run` "Run JVM applications using Maven exec plugin commands" | `mainClass` (`-Dexec.mainClass`), `module` (`--projects`), `args` (`-Dexec.args`) | `mvn [--projects <module>] compile exec:java -Dexec.mainClass=<class> [-Dexec.args=<args>]`: `exec:java` compiles nothing, so `compile` first; the arguments quoted for the plugin's own split (a word with a space in `"…"`, one with `"` in `'…'`) |
| `java-source-run` "Run java source-code programs" | `sourceFile`, `options` (JVM options; an element's words split as a shell would, as Fleet's own example `"--source 10"` asks), `args` | `java <options> <sourceFile> <args>` (JEP 330; JEP 458's programs of several files from Java 22) |

`tasks` and `options` are read as an array or as one string of words, `args` as every row's;
Fleet's variables are expanded in each field; a `maven-run` without `mainClass` and a
`java-source-run` without `sourceFile` are refused naming the field. The program is the
project's **wrapper** where it has one (`gradlew` in the build's root, the nearest folder up
with `settings.gradle[.kts]`; `mvnw` in the folder of the pom or one above it in the same
reactor; through `sh` where the script lost its mode), else `gradle` or `mvn`; for
`java-source-run` `java`. Every one starts through the workspace's resolver, so the chosen JDK
(lane A's kind) is `JAVA_HOME` and first on `PATH` for Gradle, Maven and `java` alike; with
none chosen (point 10) they run with the user's own environment.

**What WEEP adds** (decision 10: a click is the user's act): nothing to any line but what the
row's fields say. No `--offline` or `-o`, so a run fetches what the build asks for with the
user's own network; no `--no-daemon`, so Gradle's daemon stays as the user's own shell leaves it;
the wrapper's download of its distribution is the same click's (decision 9). No
`JAVA_TOOL_OPTIONS` either: the network guard of rung 1 is on the servers' rows, for what WEEP
starts by itself, and a run's console would print the JVM's "Picked up" line.

**Run icons** (`weep_syntax`'s `entry_points`, its `jvm_entry.rs`):

- Java: a method `main` returning `void`, not `private` or `abstract`, without type parameters,
  taking nothing or one `String[]` (`String... a`, `String a[]`), as Java 25's launch protocol
  (JEP 512) finds one: `static` in a class, an interface, an enum or a record, or an instance
  method of a class; or a compact source file's top-level `void main()`. The mains of one type
  only, the first top-level type that has one (a run starts one class; `java <file>` the first
  class of its file); a nested type's `main` gets none.
- Kotlin: a top-level `fun main()` or `fun main(args: Array<String>)` (`vararg args: String`,
  `suspend` too), no receiver, no type parameters, no result but `Unit`; else a `@JvmStatic fun
  main` in an `object` or a class's `companion object`.

The class an icon starts (`SyntaxTree::main_class`): `pkg.App`; a Kotlin file's facade
`pkg.AppKt` (the stem's first letter upper case, other characters a Java name refuses as `_`,
or `@file:JvmName`'s name); an object's or a companion's class; a compact file's own name. What
it starts (`pack::program_launch`, `weep_run::jvm::launch_of`), read off the saved file and the
build files, nothing run:

- a file in a **Gradle project** (a build file in its folder or above): the project's `run`
  task (`:app:run`, from the build's root) where the project applies `application` and names
  this class as its `mainClass` (or names none); else a task an init script of WEEP's registers,
  `<Class>.main`, a `JavaExec` on the source set's run time class path (`test` for a file under
  `src/test`) with the class as its main, in Fleet's `initScripts` field, so the build compiles
  what it needs and the project's toolchain is its launcher;
- else a file in a **Maven module**: `maven-run` with the class, the module by its path from the
  reactor's root, run there;
- else a Java file: `java-source-run` of the file in its folder. A Kotlin file outside a build
  has no icon's run (nothing compiles it but a build): its entry point is found and no row.

**Rows offered** (`pack::offered_runs`, the .NET and Go packs' seam; `weep_run::jvm::offered_rows`),
per build file among the workspace's files (build outputs, `target`, `out`, `node_modules` and
hidden folders skipped): a `gradle` row running the project's `run` for each Gradle build file
that applies `application` (read as text: `id 'application'`, `id("application")`, a bare
`application` in `plugins { }`, `apply plugin: 'application'`; comments skipped), named by its
folder, the root project by `rootProject.name`; a `maven-run` row for each pom naming its main
class (`<mainClass>`, else the property `exec.mainClass`, one `${property}` of the file
followed), named by its `artifactId`. A run.json row running the same (a `gradle` row whose task,
read from its folder, is that `run`; a `maven-run` row of that class) or of the same name keeps
it; two of one name are told apart by their folders. Written into run.json only on Edit.

**What makes it show** (rule 4; `pack.rs`' `jvm_runs_wait_for_a_java_or_kotlin_file`): the rows
and the icons with a `.java` or `.kt` file in the workspace; a `build.gradle`, a
`settings.gradle` or a `pom.xml` alone offers nothing.

- **Tested** (gpui-free): `weep-syntax`'s `entry::jvm_entry::tests` (every form above and
  those refused, the class's names); `weep-run`'s `jvm::tests`: each type's line with Fleet's own
  examples, the wrappers, init scripts written once and as they are, the build files read, a
  project's path, what an icon starts in each kind of project, the rows offered and kept out; and
  against the real tools (each skipped with a message without them): `java` on a source file
  with its arguments, a compact source file (`--enable-preview --source 21` as the row's
  `options` before 25) and, from 22, a program of two files; Gradle 8.14.4 offline on a project of
  no dependency, its offered row with `--args` and two icons' rows through the init script
  (a main class and a test class's); and behind **`WEEP_TEST_JVM_DEPS`** (a folder the tests
  fetch into: Maven's plugins into its `m2`, Kotlin's Gradle plugin into its `gradle`) Maven
  3.9.12's offered `maven-run` of a reactor's module with its arguments, an icon's row of another
  class and a `maven` row's `package`, and Kotlin's application and a second file's facade
  through Gradle. Run with OpenJDK 21.0.13.1 (all) and 25.0.5.1 (the `java` test). Every JVM's
  home, Gradle's and Maven's folders in the test's temporary folder; `--no-daemon` given by the
  tests; nothing written into the real home. `pack.rs`' rule 4 test; `weep-lang`'s run type
  lookups; `cargo test -p weep` (998), `-p weep-run`, `-p weep-syntax`, `-p weep-lang`, `-p
  weep-pack`; clippy clean in the lane's files; `tools/windows/cross.sh check --workspace
  --all-targets` (clean).
- **Seen** on a screen at scale 2 (`xprobe.py`), OpenJDK 21.0.13.1, Gradle 8.14.4 on `PATH`, every
  JVM's home and `GRADLE_USER_HOME` in a scratch folder, a workspace of a Gradle build (`shop`,
  an application `app` with `App.java` and `Other.java`), a lone `Hello.java` and a Kotlin Gradle
  project (`kt`, `tool.kt`). In the `fleet` skin (display 490): the icon on `App`'s `main`, its
  box "Run 'App'" (no Debug row: no adapter before rung 4), the run tab "gradle :app:run" with
  Gradle's daemon starting and "app says"; `Other`'s icon run as "gradle --init-script
  …/weep/gradle-init/run-main-….gradle :app:Other.main", "other runs on 21.0.13.1" (the chosen
  JDK); `Hello.java`'s as "java Hello.java"; the Run popup's offered rows "app" and "kt"; "kt"
  run as "gradle run" (the fixture's own `mainClass` named a class it lacks, and Gradle said
  so); `tool.kt`'s icon run as `:ToolKt.main`, "tool runs". In the `tui` skin (display 491):
  the `▶` cell on `Other`'s `main`, its box, the init script's run with "exit 0", the popup's
  rows in its box. The daemons stopped after (`gradle --stop` under the scratch homes).
- **Left**:
  - A run tab of a Kotlin file's row showed Java's icon (the type's row is `java`'s): Kotlin's
    since the join, by the class's name (`…Kt`); the Run popup's rows keep Java's.
  - `maven-run` in a reactor whose module needs a sibling: `--projects` without
    `--also-make` finds the sibling only once installed (Maven 3); not tried.
  - Fleet's `maven.home` and `maven.user.settings` reach a run's line since the join (the one
    program rule; `-s <file>` unless the row's `args` name one).
  - A compact source file on Java 21 to 24 needs the user's `--enable-preview --source N` in
    `options`; Java's own words say so, no notice of WEEP's.
  - A failed `javac` or `kotlinc` line in a run tab reaches Problems since the join: the build
    tools' text lines for a `gradle`, `maven` or `maven-run` row, `JAVAC_LINES` for a
    `java-source-run` row.
  - Windows: the wrappers `gradlew.bat` and `mvnw.cmd` are chosen there, a bare `mvn`
    (`mvn.cmd`) is left to the resolver; type-checked only. A Kotlin icon outside a build has no
    run. Fleet's own JVM runs were not seen (its backend).

## Rung 3: tests

Built 2026-12-22 (`lane/java-test`, lane C), checked against nixpkgs' OpenJDK 21.0.13.1, Gradle
8.14.4 and Maven 3.9.12 (Surefire 3.2.5, its default), with JUnit Jupiter 5.11.4, JUnit 4.13.2,
TestNG 7.10.2, Kotlin 2.1.21's `kotlin.test` and JaCoCo 0.8.13 (Gradle's) and 0.8.14 (Maven's
plugin). Two runners behind the common seam (`weep_run::testing::runner`), on the `java` and
`kotlin` rows (`test_runners`): `gradle-test` for Fleet's `gradle` type, `surefire` for its
`maven` type; `own_rows_only` is false, so a `command` row that runs Gradle's tests or Maven's is
followed too. What both share is `weep_run::testing::junit`.

**Gradle** (`weep_run::testing::gradle`, decision 4):

- **Followed**: `gradle` or a project's `gradlew` with a test task among its tasks (`test`,
  `:app:test`, `integrationTest`; not `cleanTest`, `compileTestJava`, `jacocoTestReport`), no
  `--dry-run`, help or `tasks`.
- **The init script** (`testing/gradle/weep-tests.gradle`, WEEP's own writing, built in) is
  written into WEEP's cache (`test-reports/weep-gradle-tests.gradle`, rewritten only when it
  differs) and passed with `--init-script`; nothing is written into the project. On every
  `Test` task it adds a test listener and an output listener that print one line an event,
  `##weep-test {json}`: the task with its project's folder, a class started, a test started,
  its output, its end with result, time and failures (Gradle's own failure details since 7.6:
  the framework's message, class, stack trace and, for an assertion, its expected and actual
  values; the exception alone before), a class's end with a failure outside its tests, the
  task's end. It also makes each test task run every time (`upToDateWhen { false }`, no cached
  result: a run the user asked of the Tests tool runs the tests) and lets a `--tests` filter
  match nothing in a project (`failOnNoMatchingTests = false`), so that a rerun naming one
  project's tests in several tasks does not fail the others. Checked under the configuration
  cache too (`org.gradle.configuration-cache=true`: stored, then reused, the events the same).
- **The plan** adds `--console=plain` and `--continue` (a project's failed tests do not stop
  another's) unless the command has them. **Nothing for the network** (decision 10): a test run
  is the user's act and runs Gradle as the user's shell would; the live tests add `--offline`
  themselves.
- **The tree**: each test task (`:test`, `:app:test`; the tool leaves a lone one out), its
  outermost classes (their `@DisplayName` as the label), a nested class (`@Nested`, a JUnit 4
  static nested class) a group, a parameterized test's invocations under their method
  (`positive(int)` over `[2] 2`); a test's row shows its display name where the run gave one
  (`strings differ`, `[2] 2`; through the plan's `junit::Displays`, which its reader fills and
  its dialect reads). A test's name, which its events carry and filters are made from, is its
  class's binary name, `#` and Gradle's name: `demo.CalcTest$Negative#halvesDown()`.
- **Places**: a test's row jumps to its method, read as text from its class's file
  (`src/<set>/{java,kotlin,groovy,scala}/<package>/<Class>.java` or `.kt`, else a Kotlin file of
  the package that declares the class); a failure's place is the stack trace's first frame in
  the test's class (else in any class of the project's sources).
- **Failures**: the two sides from Gradle's details, else from the message (JUnit 5's
  `msg ==> expected: <a> but was: <b>`, JUnit 4's `expected:<a> but was:<b>`, TestNG's
  `expected [a] but found [b]`), "expected" on the left; an exception that is no assertion
  says its class (`java.lang.IllegalStateException: boom`). A class failing outside its tests
  is a failed row `(class failed)`.
- **Without the script's lines** (a Gradle that could not take it), the run's end reads
  Gradle's own JUnit XML, `build/test-results/<task>/TEST-*.xml` written during the run,
  four folders down (those names are display names, so such a run's rerun filters are rough).
  A build that fails before the tests (a compiler's error) is said as the build's failure.
- **Rerun failed**: the failed tests' tasks with `--tests <class>.<method>` each (a nested
  class by its binary name, `demo.A$B.m`, as Gradle and IDEA's own Tooling API runs take it;
  a parameterized test's method whole; a `(class failed)` row its class), the run's other
  options kept, its own `--tests` dropped.

**Maven** (`weep_run::testing::surefire`):

- **Followed**: `mvn` or `mvnw` through `test`, `verify`, `integration-test`, `surefire:test`
  or `failsafe:integration-test`, tests not skipped (`-DskipTests`, `-Dmaven.test.skip`).
  `package`, `install` and `deploy` run tests too but stay in a run tab.
- **The plan** runs the command as it is, adding only `-Dsurefire.failIfNoSpecifiedTests=false`
  to one that names tests (`-Dtest=`), so that a module with none of them passes.
- **The reader**: Maven gives no event a test. A class's suite comes with its `Running
  demo.CalcTest` line; at each count line (`Tests run: …, Time elapsed: … -- in <class>`;
  `- in` before Surefire 3.2) the module's reports written since its `T E S T S` banner
  (`target/surefire-reports/TEST-*.xml`, Failsafe's `failsafe-reports`; the module from
  Maven's `--- surefire:…:test (default-test) @ <artifactId> ---` line and the modules'
  `pom.xml` files, four folders down) give the class's tests: outcome, time, output, failure,
  skip reason. Each case goes by its own `classname`: Surefire 3.2.5 wrote a JUnit 5 class's
  nested class's tests and its own into the nested class's file and left the outer class's
  empty (seen). The tree: the module (left out when alone), the outermost class, as Gradle's;
  Surefire names a test by its method (`strings`, `positive(int)[2]`), not its display name.
- **Rerun failed and one test**: `-Dtest=<class>#<m1>+<m2>,<class>` (Surefire's own selector,
  checked against a nested class's `demo.CalcTest$Negative#halvesDown`).

**The gutter** (`weep-syntax`'s `jvm_tests`): a Java method or Kotlin function annotated `Test`,
`ParameterizedTest`, `RepeatedTest`, `TestFactory` or `TestTemplate` (JUnit 5, JUnit 4, TestNG,
`kotlin.test`; by the annotation's last name), in a class, at any depth; a class with a test a
group, the outermost titled by its full name with the file's package, a nested one by its own;
`Disabled`, `Ignore` and TestNG's `enabled = false` skipped. The runners claim a file under a
test source set (`src/<a set whose name says test>/`) of a project whose nearest build file is
theirs (a Gradle file beside a `pom.xml` makes it Gradle's), and make a row for each icon:
Gradle's the set's task (`test`, `integrationTest`) in the project's folder with `--tests`,
Maven's `test` with `-Dtest=<class>#<method>` from the reactor's top folder (`-pl <module>
-am` for a module of several). **These rows are `command` rows** (`gradle::stand_in`,
`surefire::stand_in`) until lane B's `gradle` and `maven` types exist; the program is the
project's wrapper when its distribution is already downloaded (`~/.gradle/wrapper/dists`,
`~/.m2/wrapper/dists`), else `gradle` or `mvn` on `PATH` (decision 6). `pack.rs`' `offered_runs`
offers one row per Gradle project and test set and per Maven module with test sources ("All
tests in app"), written into run.json only on Edit.

**Coverage** (`weep_run::testing::jacoco`): JaCoCo's XML report read as per-line hits (a line
that ran one hit, JaCoCo counting none; partial where some of its instructions or branches never
ran), each file found by its package in the project's source folders, as the Coverage tool's
neutral shape; two `Coverer`s, `GRADLE_COVERER` and `MAVEN_COVERER`, which lane E's build tools
hand the tool. **No build file is edited**:

- Gradle: the same init script with `-Dweep.jacoco.xml=<file>` applies Gradle's own `jacoco`
  plugin to every project with Java's plugin, runs `jacocoTestReport` after `test` and writes
  each project's XML report to WEEP's file in the system's temporary folder (named on the
  script's `coverage` lines; removed after reading). Gradle's agent comes from the project's
  repositories as any dependency does.
- Maven: JaCoCo's Maven plugin by its full, pinned name, `org.jacoco:jacoco-maven-plugin:0.8.14`
  (`prepare-agent`, the row's phases, `report`), with `-Dmaven.test.failure.ignore=true` so that
  failed tests still leave their report; each module's `target/site/jacoco/jacoco.xml`.

Both are the user's click with the user's network, as a test run (decision 10); they leave
what the build tools leave (`build/jacoco/test.exec`; `target/jacoco.exec`, `target/site/jacoco`).
IDEA's way (its JaCoCo agent on a JVM it starts itself, never through Gradle: the probe) needs a
class path WEEP does not compute (decision 4).

- **Tested** (gpui-free): `weep-run`'s `testing::junit` (names, rows, display names, the
  messages' sides, stack frames, the declarations' scan, JUnit XML, places in a Kotlin file of
  another name), `testing::gradle` (commands, the script written once into the cache, the
  reader on runs captured from Gradle 8.14.4 with the script, `fixtures/`: JUnit 5, JUnit 4,
  TestNG, Kotlin and two projects of one build; a build failing before its tests, the XML
  read without the script; rerun's arguments; the gutter's claim and rows; the wrapper's
  check), `testing::surefire` (the same on a captured Maven run with its two reports), and
  `testing::jacoco` (the report, merging, the coverers' arguments and words); and against the
  real tools, offline, every JVM's home in a temporary folder: Gradle runs the JUnit 5
  project live, its failed tests again and one nested test by the gutter's row; Maven the same
  by `-Dtest`; JaCoCo through each, `Calc.java`'s lines as the tests ran them. `weep-syntax`'s
  `jvm_tests` (Java's and Kotlin's shapes); `weep`'s `pack::tests::jvm_tests_wait_for_a_java_or_kotlin_file`
  (rule 4: build files alone offer nothing). `cargo test -p weep-run` (290), `-p weep-syntax`
  (123), `-p weep-lang`, `-p weep-pack`, `-p weep` (998).
- **The live tests' jars**: `WEEP_TEST_GRADLE_USER_HOME` names a Gradle user home holding JUnit
  5.11.4 and Gradle's JaCoCo, `WEEP_TEST_MAVEN_REPO` a Maven repository holding Surefire's JUnit
  Platform provider, JUnit 5.11.4 and `jacoco-maven-plugin` 0.8.14 (each primed once by a run of
  the tests' own project with the network, into scratch folders); without them, or without
  `gradle`, `mvn` and `java` on `PATH`, those tests skip with a message.
- **Seen** on a screen at scale 2 (`xprobe.py`), OpenJDK 21.0.13.1, Gradle 8.14.4 and Maven 3.9.12
  on `PATH`, every JVM's home and Gradle's user home in a scratch folder, a workspace of a Gradle
  JUnit 5 project, a Gradle Kotlin project and a Maven JUnit 5 project. In the `fleet` skin
  (display 510): the run icons on `CalcTest`'s class and each test method; its menu ("Run
  'CalcTest'", "Debug 'CalcTest'"); the class run, the Tests tool filling as Gradle ran (4
  failed, 4 passed, 1 ignored; `Negative > halvesDown()`, `positive(int) > [1] 1, [2] 2, [3] 3`,
  `strings differ`), a failed invocation's pane with its trace; Rerun Failed running again; a
  Kotlin file's icons (`` `doubles two` ``) and one test by its icon (`CalcTest.doubles two`,
  1 passed). In the `tui` skin (display 511): the Maven project's icons (`▶` in the gutter's
  first cell), its class run through Surefire with the same tree in method names (`[2]`, the
  module's row left out), the failed test's trace, and `± Diff` showing expected `2` and actual
  `3`. The daemons the app's runs left stopped after (`gradle --stop` under the scratch user
  home); nothing written into the real home.
- **Left** (for the owner, and the join):
  - Coverage reaches the app since the join (the build tools hand the Coverage tool
    `GRADLE_COVERER` and `MAVEN_COVERER`), the rows the Tests tool and the gutter make are
    Fleet's `gradle` and `maven` rows (`gradle::test_row`, `surefire::test_row`; the stand-ins
    are gone, and a run.json's `gradle` row that runs a test task is followed), and **debug
    one test** is a `gradle` or `maven` row of the one test handed to rung 4 (`debug_one`).
  - Maven's tree has no display names (Surefire's XML names methods) and no live row per test
    (a class's tests come at its end, decision 4). Maven's offered row for a module of several
    runs `-pl <module> -am`, so the modules it needs run their tests too.
  - The comparison's title names the test's full name (`demo.CalcTest#positive(int)[2]`), not
    its row's words (the common tool's form).
  - A Gradle run read from its XML (no script lines) names tests by their display names, so
    its rerun filters may match nothing.
  - Not checked: Gradle before 7.6 (the script's fallback to the exception), Spock and Kotest
    (they run through the same task and show as their engines name them), JUnit 6, Windows.
## Rung 4: debug

Built 2026-12-22 (`lane/java-debug`, lane D), tested against JDT LS 1.58.0 with java-debug
0.53.2 (nixpkgs' `vscode-extensions.vscjava.vscode-java-debug` 0.59.0) and 0.53.1 (Maven
Central), the debuggee on OpenJDK 21.0.13.1 and 25.0.5.1.

**java-debug's licence** is EPL-1.0 (the jar's `Bundle-License`, and its repository's
`LICENSE.txt`); the VS Code extension around it is MIT. The table of sources said MIT for the
plugin: corrected.

- **The adapter** (`weep_dap::JAVA_DEBUG`, `adapter = "java-debug"` on the `java` row) has no
  program: its jar is what is found (`weep_dap::jvm::find_jar`: the newest
  `vscjava.vscode-java-debug-*/server/com.microsoft.java.debug.plugin-*.jar` in VS Code's
  extension folders, else WEEP's `adapters/java-debug/0.53.1/`). Missing, the debug start says
  so with "Install into WEEP's folder" (the adapters' notification), whose click fetches the
  one pinned jar (`install::JAVA_DEBUG_RELEASE`, size and SHA-256 checked, kept whole:
  `Release::whole`) and starts the running JDT LS again so it loads it
  (`restart_servers_loading`).
- **Server bundles** (a new server-row field, data: `bundles = { at = "bundles", names =
  ["java-debug"] }` on `jdtls`, `weep_lang::Bundles`, `docs/plugins.md`): each name's file,
  found by `weep_dap::bundle_file`, goes into `initializationOptions.bundles` at the server's
  start (`ServerCommand::set_bundles`); none found, none handed.
- **The new common seam, no language named**: a debug session whose adapter lives in a language
  server. `DebugPlan::Server(ServerPlan)` (`debugger.rs`): the server row's id and a function
  that, from the answers so far, asks the next `workspace/executeCommand` (`ServerStep::Ask`) or
  gives the plan (`ServerStep::Done`); `workspace/debug.rs`' `run_server_plan` asks each through
  `smart.rs`' `ask_server_command` (the row's running server, started for the root when Smart
  Mode is on and none runs; answered with an error when it goes), each command's line in the
  session's run tab ("Eclipse JDT LS: vscode.java.resolveMainClass"). The adapter's address is
  `weep_dap::Configuration::address`: a session whose start names one is a connection there,
  whatever the adapter (`adapters::first_address`), and the run tab says "java-debug at
  127.0.0.1:<port>". Beside it two small common pieces: `Client::custom` (an adapter's own
  request, answered `Response::Custom`) with `DebugSession::custom_request`, and
  `Client::set_reload_after_build` (below).
- **The plugin's commands** (`weep_lsp::jdt`): `vscode.java.buildWorkspace`, `resolveMainClass`
  (asked with no argument: a folder's or a file's URI was answered with none, seen),
  `resolveClasspath`, `startDebugSession`; their params and answers as plain functions.
- **What a row starts** (`workspace/debug_jvm.rs`, reached by `pack::debug_start`'s arm):
  - Fleet's `java-source-run` (`sourceFile`, `args`, `options`) and `maven-run` (`mainClass`,
    `args`): build, the main class (the file's, or the one named), its class path, the port,
    then java-debug's `launch` with the row's arguments, JVM options, folder and variables, on
    the workspace's JDK's `java` (`javaExec`, `weep_toolchain::active_of("jdk")`), the program's
    output as the adapter's `output` events (`internalConsole`);
  - Fleet's `gradle` with a `run` or `Test` task: the port, then the build tool's line with
    `--debug-jvm` after that task as a prelude, and java-debug's `attach` to `localhost` at the
    port the JVM names ("Listening for transport dt_socket at address: 5005",
    `jvm::listening_port`); `maven` with a phase from `test` on: the same with
    `-Dmaven.surefire.debug`. A test (rung 3's one test) is such a row. The build lines are a
    **stand-in** (`stand_in_build_line`: the wrapper in the row's folder or above, else `gradle`
    or `mvn`) for lane B's `weep-run/src/jvm.rs`;
  - WEEP's own `weep.jvm-attach`: the port, then the attach.
  None of Fleet's four types is in the `java` row's `run_types` yet (lane B's line), so until the
  join only `weep.jvm-attach` reaches java-debug from run.json.
- **Hot code replace**: java-debug reports each JDT LS build with a `hotcodereplace` event
  (`BUILD_COMPLETE`) and replaces nothing by itself whatever its own `hotCodeReplace` setting
  (seen: `auto` and `manual` alike; `vscode.java.updateDebugSettings` with that key alone fails
  inside JDT LS). So the client does it: with Fleet's
  `java.debugger.reloadClassesAfterCompilation` on, the classes are replaced at once
  (`redefineClasses`) and the console says "Reloaded Hello."; off, it says once that they can
  be. Fleet's `debug/reload-changed-classes` ("Reload Changed Classes", offered only where a
  Java file is, `pack::LANGUAGE_ACTIONS`) asks it on the user's word. A replace while stopped in
  a changed method pops that frame, which runs again with the new code (seen: `z=17`).
- **The closing rule** (a closed window detaches an attached session and terminates a launched
  one) holds through the client's `part` as for every adapter: an attached JVM ran on to its
  end after the session stopped (seen and tested).
- **The debug JVM is the user's program**: java-debug starts it from JDT LS' process, so it
  inherited the server's `JAVA_TOOL_OPTIONS` with the network guard (seen: `jdk.net.hosts.file`
  set in the program). A launch therefore names `JAVA_TOOL_OPTIONS` itself, the user's own
  (WEEP's environment's, empty when unset) unless the row sets it (`users_own_tool_options`;
  seen: no guard, though the JVM then prints "Picked up JAVA_TOOL_OPTIONS:" with nothing after
  it). A program a build tool starts (`--debug-jvm`) runs under WEEP's own environment.

**The Kotlin check** (decision 3; observed with java-debug 0.53.2 in JDT LS 1.58.0 on a folder
holding `Hello.java` and `Main.kt`, the Kotlin compiled by `kotlinc` 2.3.21 and run waiting for
a debugger, java-debug attached): a line breakpoint in `Main.kt` is never verified and never
stops (java-debug maps a line to a class through JDT's Java parser); a method breakpoint
`demo.MainKt#twice` does stop, the frames are named (`MainKt.twice(int)`, line 4) but carry no
source (no `.kt` file is found), the locals show (`n = 4`, `int`), a step works, an evaluation
fails ("please specify projectName", and would be Java's anyway). `kotlin-lsp` beside it changes
nothing: java-debug asks only JDT. Kotlin's row therefore gets no adapter; nothing extra was
built. A Kotlin program run through Gradle can still be attached to with WEEP's
`weep.jvm-attach`, without line breakpoints.

- **Tested** (gpui-free): `weep-dap`'s `jvm::tests` (the launch's and attach's arguments, the
  address the tree connects to, the quoting, the JDWP line, the jar's places, the words),
  `install::tests` (a whole file kept, the pin); `weep-lsp`'s `jdt::tests` (params and answers)
  and `servers::tests::jdtls_is_handed_its_bundles_found`; `weep`'s
  `workspace::debug_jvm::tests` (every row's steps and plan, the stand-in lines); and **the live
  test** `jdt::live::java_debug_inside_jdtls_launches_stops_steps_and_attaches`: real JDT LS with
  the real jar, a launch with a line breakpoint verified and hit, the stack, the locals, an
  evaluation (`n * 10 + 1` = 41), a step, the file changed and saved and the class replaced by
  the client after JDT LS' build, the output; then an attach to a JVM waiting at its own port,
  the stop, `redefineClasses` with nothing changed, the detach with the program running on. It
  skips without `WEEP_TEST_JAVA_DEBUG_JAR` (the jar), `jdtls` on `PATH`; `WEEP_TEST_JDK` names
  the debuggee's JDK. Run with both jars and both JDKs (11 s each). `cargo test -p weep` (1006),
  `-p weep-dap`, `-p weep-lsp` (224), `-p weep-lang`, `-p weep-pack`;
  `tools/windows/cross.sh check --workspace --all-targets` (clean).
- **Seen** on a screen at scale 2 (`xprobe.py`), JDT LS 1.58.0 and OpenJDK 21 on `PATH`, every
  JVM's home in a scratch folder: in the `fleet` skin (display 530) a folder with `Hello.java`
  and a `weep.jvm-attach` row: the debug start's card "No debug adapter found" with java-debug's
  words and "Install into WEEP's folder"; its click fetched 0.53.1 from Maven Central into the
  scratch config's `adapters/java-debug/0.53.1/` and JDT LS started again; a JVM waiting on 5005,
  the row debugged again: the run tab "Eclipse JDT LS: vscode.java.startDebugSession", "java-debug
  at 127.0.0.1:<port>", the stop on line 3 in `Hello.twice(int)`, Threads & Frames with
  java-debug's thread names, Local `n: {int} 4`, the console's evaluation of `n` (4), "Reload
  Changed Classes" from Goto's Actions and its console line "No class changed: nothing was
  reloaded."; Stop detached it, the program printed `z=13` and `again=8`. In the `tui` skin
  (display 531) the same attach with the jar found as the user's own (a VS Code extension folder
  in the scratch home): the run tab's lines, the stop, the frames. On display 532, with a binary
  built for the probe alone with `java-source-run` added to the row's `run_types` (lane B's line,
  reverted after): the row's launch with its four command lines in the run tab and the stop; the
  setting on, line 3 edited and saved while stopped: "Reloaded Hello." in the console.
- **Left**:
  - Since the join Fleet's four types reach java-debug: a `java-source-run` and a `maven-run`
    row are launched by java-debug, a `gradle` or `maven` row is its own line (the one program
    rule's, with Fleet's Maven keys) with `--debug-jvm` after its first `run`, `Test` or
    `<Class>.main` task or `-Dmaven.surefire.debug`, attached to at its "Listening" line
    (`debug_jvm.rs`' `debug_build_line`); the run icons' and a single test's Debug come as such
    rows. What of it was seen live is in "The join".
  - The run tab shows each command as a block of its own (`RunLineKind::Command`), with room
    between them; a lighter form for steps is not made.
  - A main class JDT LS does not know yet (its import still running) is refused with words, not
    waited for.
  - Exception breakpoints: java-debug's `caught` and `uncaught` filters come through the common
    store unchanged, not seen on a screen; data, function and log breakpoints likewise.
  - `debug/reload-changed-classes` is not bound to a key (Fleet's default chord unknown); the
    setting has no row on a Settings page.
  - Windows and macOS: the jar's places and the attach are platform-free; not run there.

## Rung 5: build

Built 2026-12-22 (`lane/java-build`, lane E), tested against Gradle 8.14.4 and Maven 3.9.12 on
OpenJDK 21.0.13.1, `kotlinc` 2.3.21's lines read as captured. Two gpui-free crates,
`weep-gradle` and `weep-maven`, the sixth and seventh build tools (after cargo, npm, CMake,
`pyproject` and `gomod`; the .NET join's `weep-dotnet` renumbers them).

**Two build tools on one row** (decision 6). The language table had one build tool a row, and
a pack could claim a build tool on one of its rows only; Java's and Kotlin's both need both. A
row field of WEEP's own pack format, **`more_build_tools`** (`[{ name, manifests }]`, read
beside `build_tool`; `weep_lang::Language::build_tools`, `build_tool_of_manifest`), and a
build tool claimed once a pack whichever of its rows name it (`weep_pack::claims`, as a test
runner already was). The rows: `java` and `kotlin` each `build_tool = "gradle"` with
`settings.gradle(.kts)`, `build.gradle(.kts)` and `libs.versions.toml`, `more_build_tools =
[{ name = "maven", manifests = ["pom.xml"] }]`, `manifest_alone = false`. `pack.rs` reads every
build tool of a row where it read the one (`pack::build_tools`: the tools present, the
manifests read, a manifest's tool and help, the lookups keys, a step's text lines). **How
`pom.xml` attaches with no row of its own** (decision 11): a manifest is found by its file
name among the rows' build tools' manifests (`weep_lang::of_manifest`), so `pom.xml` is Maven's
manifest of Java's and Kotlin's rows; it gets the tree and the help while a `.java` or `.kt`
file is in the workspace, and stays plain text with nothing else. A build file alone brings
nothing (rule 4, `pack::tests::gradle_and_maven_come_with_a_java_or_kotlin_file`).

**Gradle's tree** (`weep_gradle::project`; "Gradle", header "Projects", the pack's icon
`weep/file-groovy`, the tui glyph `▲`; estimates):

- The build's root is the nearest folder with a settings script; its projects are the settings
  script's `include` lines read as text (Groovy's and Kotlin's, `include 'a', ':b:c'`,
  `include("a")`, multi-line lists, a nested path's parents, `project(':x').projectDir =
  file('…')`), with `rootProject.name`; an `includeBuild` is said in a note, not read.
- **Tasks, without a daemon started unasked**: until the user clicks "Reload project", a
  project's tasks are those its build script's plugins bring (`plugins { }` and `apply
  plugin:`, read as text: `java`, `java-library`, `application`, Kotlin's `kotlin("jvm")`, Spring
  Boot's; Gradle's own names, groups and descriptions), noted "from the build script". The click
  runs Gradle with **WEEP's init script** (`weep-init.gradle` in WEEP's cache, written on the
  click): its task `weepTasks` writes Gradle's own list of the build's projects (with their
  folders) and of every task with its group and description into `gradle/tasks-<hash>.tsv` in
  WEEP's cache, and the tree reads that from then on, until a build or settings script is newer
  than it. Grouped as Gradle's `tasks` groups them, "other" last.
- A project's dependencies as its script writes them (`'g:a:v'`, the map notations, a
  catalog's `libs.x.y` read through `gradle/libs.versions.toml`), note "version ·
  configuration"; its subprojects nested.
- **Clicks only**: a task (`gradle :app:run`; the root's by its bare name, which Gradle runs in
  every project that has it); on the root, **Reload project** (`--init-script <WEEP's>
  --no-configuration-cache -PweepOut=<file> weepTasks`) and **Download dependencies** (its
  `weepResolve`: every resolvable configuration of every project, leniently), after both of
  which the projects are read again. These run as the user's own act and may use the network
  (decision 10: no `--offline`); nothing of WEEP's own starts Gradle.

**Maven's tree** (`weep_maven::project`; "Maven", header "Modules", the icon `weep/file-java`,
the tui glyph `▼`):

- The reactor's root is the outermost folder whose `pom.xml` lists the one below as a module;
  modules from `<modules>` (and the profiles' `<modules>`, shown while their profile is chosen),
  8 levels deep, a missing one said in a note. Read by WEEP's own tolerant XML reader
  (`weep_maven::xml`, chars kept for the help); nothing inherited or interpolated.
- A module: its artifactId, "groupId:version" and its packaging but `jar`; **Lifecycle** (`clean
  validate compile test package verify install site deploy`, IDEA's list by its help pages),
  **Plugins** (`<build><plugins>`: a plugin by its prefix where its name follows Maven's rule,
  `maven-compiler-plugin` → `compiler`, `exec-maven-plugin` → `exec`, else `g:a:v`; under it the
  goals its `<executions>` name: **plugins' goals as far as the file tells**, a goal a plugin
  binds by itself is not listed), **Dependencies** ("version · scope"), **Modules**; the root's
  **Profiles** as check boxes, an active-by-default one checked.
- **Clicks only**: a phase or a goal of the root or of one module (`mvn -pl core compile`),
  with `-P` for the profiles whose choice differs from their default (`it,!fast`) and `-s` for
  Fleet's `maven.user.settings`; on the root **Reload project** (`mvn validate`: Maven reads
  the whole model, fetching the parents and imported BOMs it lacks) and **Download
  dependencies** (`mvn dependency:go-offline`), after which the modules are read again.

**The program, the wrapper first** (`weep_maven::program`, both crates): the project's
`gradlew` or `mvnw` where its distribution is already downloaded (Gradle's
`$GRADLE_USER_HOME/wrapper/dists/<name>/<hash>/gradle-<v>/bin/gradle`, Maven's
`$MAVEN_USER_HOME/wrapper/dists/…`, both wrappers' layouts); else Maven's from Fleet's
**`maven.home`** (the first of its "Additional maven homes", or one text) and the `gradle` or
`mvn` on `PATH`; else the wrapper all the same, which downloads its distribution on the click.
**Trusting a wrapper**: it is the project's script and runs what its `distributionUrl` names;
WEEP never starts it by itself, and while its distribution is not downloaded the tree says so
before the click, naming the host ("gradlew downloads Gradle from services.gradle.org on the
first click", "… (not services.gradle.org)" for another host; Maven's against Central). Each
click is a `command` row in the build's root, under the workspace's chosen JDK (the
toolchain's resolver gives `JAVA_HOME`; with none chosen the user's own environment), shown in
a run tab. **At the join** they become Fleet's `gradle`
and `maven` rows (lane B's types): until then a `command` row is what runs.

**A build's lines in Problems** (`TextLines`, widened for all build tools, no language named
there): `javac`'s `A.java:5: error: …` and `warning: …` (the level from the message), Kotlin's
under Gradle `e: file:///…/A.kt:3:5 message` and `w: …` (a URI, a blank after the column, the
level from the prefix), a Kotlin build script's `e: file:///…/build.gradle.kts:2:1: …`, Maven's
compiler plugin `[ERROR] /…/A.java:[4,13] message` and `[WARNING] …`, and Maven's model reader
`[FATAL] Non-parseable POM /…/pom.xml: message @ line 5, column 37`, each as captured from the
real tools. Gradle's own failure of a Groovy build script ("* Where: Build file '…' line: 2"
with its message lines further down) spans several lines and stays in the run's output.

**Maven Central help** (decision 8; `weep_maven::central`, `help`, and `weep_gradle::help`;
both found by their build tool's name, one cache folder `maven-central/`):

- **Only while `weep.maven.registryLookups` is true in the user's own settings** (one key for
  both, off by default; its Settings row "Look up artifacts on Maven Central" shows only where
  Gradle or Maven is present): `GET https://repo.maven.apache.org/maven2/<group path>/<artifact>/
  maven-metadata.xml`, nothing else, user agent `weep/<version>`, a 10 s timeout, kept 30
  minutes (a stale answer when asking fails; estimates as Go's). Off, the cache of earlier
  answers alone.
- **Refused**: a whole file when its build names any repository but Maven Central and Google's
  (a pom's `<repositories>` and plugin repositories, its parents' within the workspace through
  `<relativePath>`, Maven's `~/.m2/settings.xml` mirrors and profile repositories; a Gradle
  file's own `repositories { }`, the build's settings script's and root build script's, but
  `pluginManagement`'s; `mavenLocal()`, `jcenter()`, `gradlePluginPortal()`, `ivy`, `flatDir`
  and a `maven { url }` that is not Central's count); a `SNAPSHOT`; a coordinate not written out
  (`${…}` in its group or artifact, Gradle's `"g:a:$v"`). With lookups on the hint says why
  ("not looked up: the build names the repository corp").
- **What is read**: `pom.xml`'s dependencies, managed dependencies, plugins (Maven's group when
  none), managed plugins, plugins' dependencies, extensions and the parent, a `${property}` of
  the file followed to its `<properties>` entry; a Gradle script's string and map notations
  (Groovy's and Kotlin's); a catalog's `[libraries]` (`module`, `group` + `name`, the notation)
  with their own version or a `[versions]` entry (`version.ref`, `version = { ref }`).
  `[plugins]` are the plugin portal's and not read; dynamic (`1.+`, `latest.release`), range
  and rich versions are passed over.
- **Hint** "latest: x" after a version older than Central's newest release (Maven's version
  order, `MavenVersion`: `-jre`, `.Final`, `.SP1` are releases, `-M1`, `-RC1`, `-beta`, `-ea`
  are not); **finding** "A newer version of `g:a` is available: x" with the fix "Update version
  to x", which writes the property's or the `[versions]` entry's value where the version is
  one; "No artifact `g:a` on Maven Central" (not where Google's repository is named).
  **Completion** in a `<version>`, a property a version names, a notation's third part, a map
  notation's `version:`, a catalog's version: Central's versions newest first, pre-releases
  once a `-` or a letter is typed, no SNAPSHOT, at most 60, the newest marked "latest".

**Fleet's keys**: `maven.home` and `maven.user.settings` read through the project's choices
(the workspace's settings over the user's, as every build tool's choice); `gradle.autoImportOnSave`
is shown (as before) and **not read**: JDT LS still re-imports a saved build script itself
(`java.configuration.updateBuildConfiguration` `automatic`, owner's point 5), and wiring the
key to it needs `weep-lsp`'s server settings, outside this lane.

- **Tested** (gpui-free): `weep-maven` (22: the XML reader, POMs, Maven's version order,
  Central's client against a local HTTP server, the rules, the help's hints, fixes and
  completion, the tree, the profiles' arguments, Fleet's keys, the wrapper's layouts) and its
  live test against the real Maven, offline, a two-module reactor with a type error
  (`WEEP_TEST_MAVEN_REPO` names a local repository with Maven's default plugins: Maven core has
  none, so an offline build needs them there); `weep-gradle` (15: the lexer, settings, plugins,
  dependencies, repositories, the catalog, the listing, the tree before and after Gradle's
  listing and once a script is newer, the rows, the wrapper, the help on scripts and catalogs)
  and its live test against the real Gradle, offline with no daemon: "Reload project" lists
  the projects and tasks through the init script, a task's row fails on `javac`'s error, which
  is read as the run tab reads it, "Download dependencies" runs; `weep-cargo`'s
  `the_jvm_compilers_and_build_tools_lines`; `weep-lang`'s `a_row_may_name_two_build_tools`;
  `weep`'s `pack::tests::gradle_and_maven_come_with_a_java_or_kotlin_file`; `cargo test -p weep`
  (998), `-p weep-lang`, `-p weep-pack`, `-p weep-cargo`, `-p weep-gomod`; `tools/windows/cross.sh check --workspace --all-targets` (clean); clippy clean on the two crates. Every live run with
  `-Duser.home`, `GRADLE_USER_HOME` and the local repository in a temporary folder, under
  `unshare -rn`. **Not run**: the real Maven Central (`WEEP_MAVEN_ONLINE=1`): its user agent
  names WEEP, which this lane's experiments may not send out; the local server stands for it.
- **Seen** on a screen at scale 2 (`xprobe.py`, release build, the run under `unshare -rn` with
  loopback only; Gradle 8.14.4, Maven 3.9.12 with `MAVEN_ARGS=-o` and a scratch local
  repository, OpenJDK 21.0.13.1 on `PATH`, every JVM's home and `GRADLE_USER_HOME` in a
  scratch folder) on a workspace holding a Gradle build (`shop`: `app` with `application`,
  `lib` in Kotlin's DSL, a catalog) and a Maven reactor below it (`svc`: `core`, `app`, a
  profile). In the **`fleet` skin** (display 550): "Jump to Gradle and Maven Tool" in Goto's
  actions; the tool titled "Gradle and Maven", "Projects 2", the rows `. Gradle` and `svc
  Maven`, "Tasks from the build script" and the note under the tree; the root row's menu
  "Reload project", "Download dependencies", "Open Source File"; Reload run in a run tab ("gradle
  --init-script …", `> Task :weepTasks`, BUILD SUCCESSFUL) and the tree read again: "Tasks 20",
  `app`'s 36 tasks by Gradle's groups, the note gone; `:app:classes` double-clicked: `javac`'s
  error in the run tab and in Problems ("incompatible types: String cannot be converted to int",
  `gradle :6:1`); `svc/core/pom.xml` with a seeded cache of Central's answers (lookups off):
  "latest: 3.14.0" after `3.12.0`, the warning in Problems and its card with "Update version to
  3.14.0"; Maven's Lifecycle and Profiles, `it` ticked, "compile" run as `mvn -P it compile`, its
  `[ERROR] …Main.java:[5,29] ';' expected` in Problems as `maven :5:29`. In the **`tui` skin**
  (display 551): the same tree (`▾ . Gradle`, `▾ svc Maven`, `$ compile` rows with their `▶`, `[ ]
  it`, `[ Refresh ] [ ⋯ ]`), Reload through the row's `▶` ("Tasks 20"), the Maven error in
  Problems, the hint and warning in `pom.xml`. Two things the screen taught: a first fixture's
  `implementation` of a catalog library made `compileJava` fail on resolution (offline), which
  is no file's line and so rightly no finding; and the `${junit.version}` defined in the parent
  POM got no hint (the help follows the file's own properties). Gradle itself wrote
  `.gradle/` and `build/reports/problems/` into the project. The daemons stopped; nothing
  written into the real home (`~/.gradle` absent, `~/.m2` unchanged).
- **Left** (for the owner, and the join):
  - Since the join the trees' rows are Fleet's `gradle` and `maven` rows (`gradle_row`,
    `maven_row`: `tasks` and `args`), `gradle.autoImportOnSave` is read, and JDT LS is told to
    import again when "Reload project" or "Download dependencies" ends.
  - Gradle's own failure of a Groovy script (several lines) is not a finding; a
    Kotlin plugin's lines under Maven are read in `kotlinc`'s forms, not seen from Maven itself
    (no Kotlin plugin offline).
  - Maven's effective model (inherited plugins and their bound goals, managed versions,
    properties of the parents) is not computed; the help follows the file's own properties, so
    a version named by a parent's property gets no hint (seen).
  - Gradle's tasks of an `includeBuild` and `buildSrc` are not shown; a project made by code in
    the settings script is not seen until Gradle lists it.
  - "A list of the user's" groups that may be asked even where another repository is named
    (decision 8) is not built: such a file asks nothing.
  - The Kotlin server on Gradle's Kotlin DSL (decision 11, D.5): not checked.
  - Windows and macOS: the wrappers' `.bat` and `.cmd` names and the cache folders are in
    code, run only on Linux.

## The join

Joined 2026-12-22 on `lane/java-int`, on top of the C# and F# pack's join of the same day
(`main` at `24805e7` with that join's tree): the six lanes' trees brought in one at a time
(`java0`, then A `java-jdk`, B `java-run`, E `java-build`, C `java-test`, D `java-debug`), each
built and tested before the next, then made one piece of work and closed as "When a phase 2
milestone ends" asks. The lanes' sections above are kept as they were written, corrected only
where the join changed a fact (marked "since the join").

### Conflicts, and how each was settled

The lanes kept to their own new files as planned; they met in the shared ones, and every
meeting was a union but for those named here.

- **`packs/jvm/languages.toml`**: five lanes each added fields to the `java` and `kotlin`
  rows (`toolchain`; `run_types`; `test_runners`; `adapter` and the server's `bundles`;
  `build_tool`, `more_build_tools`, `manifests`, `manifest_alone`). One row each with all of
  them; `run_types` and `adapter` on `java` alone, as B and D wrote them.
- **`pack.rs`**: each lane's arm in the lookups (`offered_runs`, `program_launch`, the test
  rows, `debug_start`, `build_tool_named`, `manifest_help_named`, `text_messages`) and their
  tests; E's `pack::build_tools` (a row's several build tools) is the reader the others' arms
  now go through. The C# join's `LANGUAGE_ACTIONS` rule ("a start shows where any of its
  languages is") carries D's `debug/reload-changed-classes` and the join's `choose-jdk`.
- **`weep-lang`'s `lib.rs`**: D's `bundles` (`Bundles`) and E's `more_build_tools` beside
  java0's `network_key`, each a field with its default; `toml_rows.rs` writes and reads all
  three.
- **The workspace's and the crates' `Cargo.toml`**: the unions (two new members; `weep-run`
  now a dependency of both build tools' crates, see below).
- **`settings_schema.rs`**: E's lookups row (`weep.maven.registryLookups`) after the C# join's
  NuGet row, the lookups group in the packs' order.
- **`run_popup.rs`' test of the Debug buttons**: written by B for "a Java row has no
  debugger", true until D landed; it now asserts the button.
- **The documents** (`docs/java.md`'s rung table, "For the owner", "Ids" and "Left";
  `docs/weep-ids.md`; `docs/fleet-probe.md`; `docs/tui-skin.md`; `docs/plugins.md`;
  `CLAUDE.md`'s layout): each lane's text kept, then the tables and lists written once (the
  lanes had each numbered their points for the owner from 16: one list now, 1 to 49).

### What was unified

- **One rule for which Gradle or Maven starts** (`weep_run::jvm::program`, "For the owner",
  39). B started the project's wrapper whenever it was there; E's trees started it only once
  its distribution was downloaded and named the host otherwise; C and D each had a stand-in
  of their own. E's rule and helpers moved into `weep-run` (the crate all four can reach;
  `weep-maven`'s and `weep-gradle`'s `program` re-export it), and every line is built
  through it: B's four types, the run icons' rows, C's test and coverage runs, D's debugged
  build, E's tree rows, Reload and Download. Fleet's `maven.home` and `maven.user.settings`
  are told to it per workspace at each settings change, so they hold for a `maven` and a
  `maven-run` row and not only for the tree.
- **The stand-ins replaced.** C's `gradle::stand_in` and `surefire::stand_in` (rows of type
  `command`) are gone: the offered rows, the gutter's and a rerun are Fleet's `gradle` and
  `maven` rows (`tasks`, `args`), so a run.json's own `gradle` row with a test task is
  followed by the Tests tool. E's tree rows likewise (`gradle_row`, `maven_row`). D's
  `stand_in_build_line` is `debug_build_line`: the row's own line with the switch put in.
  C's `debug_one` (none before) hands rung 4 a `gradle` or `maven` row of the one test.
- **Coverage in the app**: E's two build tools carry C's coverers
  (`coverage: Some(GRADLE_COVERER)`, `Some(MAVEN_COVERER)`).
- **A build tool's lines into Problems for every JVM run**: E's `TEXT_LINES` read a `gradle`,
  `maven` or `maven-run` row's run tab whatever started it (also through `sh gradlew`), and a
  `java-source-run` row's `javac` lines have a reader of their own (`JAVAC_LINES`).
- **One network rule** ("The network"): the lanes' three statements of it (java0's guard,
  B's "a run adds nothing", E's "Reload and Download may go online") are one rule with one
  test for the click's half, and the daemons' registry keeps the two halves apart.
- **The JDK everywhere**: every line above starts through the workspace's chosen JDK
  (`weep_toolchain::command`), as do the servers and java-debug's launches; `choose-jdk`
  opens its selector.
- **What the lanes left for the join**: `choose-jdk` bound; `gradle.autoImportOnSave` read;
  JDT LS told to import again after Reload and Download; java0's skipped live test made to
  run on nixpkgs' Gradle layout; a Kotlin `main`'s run tab with Kotlin's icon.

### What the passes found, and what was done

Four passes on the joined build, each by an agent with its own scratch home, Gradle home and
Maven repository, WEEP started in a network namespace with only a loopback; what each
reported was checked against its shots and logs before it was written here.

- **A Maven test never reached the debugger** (the debug pass; lane D had not run it live).
  Surefire 3.2.5 keeps its forked JVM's standard output off the console, so the line
  "Listening for transport dt_socket at address: 5005" that the session waited for never
  came: the fork waited, the Debug tool said "Starting..." for good. **Fixed**: a Maven
  row's session now waits for Surefire's banner (`[INFO]  T E S T S`), then looks at port
  5005 five times a second until something listens there, and attaches
  (`debugger.rs`' `Then::Port`, `weep_dap::jvm::port_taken`). The look is a try to take the
  port, never a connection: a JVM waiting for its debugger takes the first connection for
  one. A port already taken when the banner comes is another program's, and nothing is
  attached to. Gradle prints the line, and keeps `Then::Line`.
- **A library's `pom.xml` in a build's output was a project** (the run and test pass:
  "Projects 4", the fourth `g5/build/tmp/.cache/expanded/zip_…/org.jacoco.agent`, the POM
  inside JaCoCo's agent jar that Gradle unpacks for a coverage run). **Fixed**: Gradle's and
  Maven's manifests are not looked for under `build`, `target`, `out`, `node_modules` or a
  hidden folder (`pack::own_manifests`, by `weep_run::jvm::in_build_output`, the rule the
  offered rows already had). Tested; not seen again on a screen.
- **Coverage's words said "through" twice** ("all the projects' tests, through JaCoCo
  through Gradle"). **Fixed**: "through Gradle's JaCoCo", "through Maven's JaCoCo plugin".
- **A user's Gradle run reused a guarded daemon** (the join's own experiment, before the
  passes): the registry of "The network". The Kotlin and network pass then saw it hold in the
  app: JDT LS' daemon and the Kotlin server's with the guard and listed in WEEP's cache; the
  daemon of a clicked test run without the guard and listed in the Gradle home; the second
  click reusing the user's own.
- **Not fixed, in "Left"**: the Kotlin server on a Gradle project without a wrapper; one
  project's failed import taking the others' with it; the build tool's tab named for npm;
  the run tab's long command line cut; what else the passes noted.

### What was tested, and against what

OpenJDK 21.0.13.1, Gradle 8.14.4, Maven 3.9.12 (Surefire 3.2.5), Eclipse JDT LS 1.58.0,
JetBrains' `kotlin-lsp` 271.4960 (the user's own install, from lane java0's scratch), Kotlin
2.3.21 (`kotlinc`) and the Kotlin Gradle plugin 2.1.21, java-debug 0.53.1 (Maven Central's)
and 0.53.2 (nixpkgs' VS Code extension's), JUnit Jupiter 5.11.4, JaCoCo 0.8.13 and 0.8.14;
all on Linux (NixOS), each JVM with `-Duser.home` in a scratch folder.

- `cargo test --workspace`: 119 test binaries, 3568 tests passed, none failed, 2 ignored
  (the real tools absent from that run's `PATH` but for the JDK, Gradle and Maven: the
  servers' live tests skip there and ran as below). `cargo fmt --all` clean; `cargo clippy
  --workspace --all-targets` with 44 warnings, the same 44 as before the pack's last fixes
  and none in a file the pack touched.
- The tests against the real tools, each in a network namespace with only a loopback
  (`unshare -rn`), the caches the lanes had primed copied into the join's scratch:
  `weep-run`'s `jvm` and `testing::{gradle,surefire,jacoco}` (47, with
  `WEEP_TEST_GRADLE_USER_HOME`, `WEEP_TEST_MAVEN_REPO` and `WEEP_TEST_JVM_DEPS`; JEP 458's
  two-file program skipped on Java 21), `weep-gradle` (15) and `weep-maven` (20) with the
  real Gradle and Maven, `weep-dap`'s `jvm` (9), `weep-toolchain`'s `jdk` and `jvm` (10),
  `weep-lsp`'s `jdt` against each of the two jars (9 each: the launch, the attach, hot code
  replace through the real JDT LS) and `jvm` (4: both servers, and the Gradle import that
  java0's lane had to skip, now with the daemons' registry asserted).
- **Not run**: `weep-maven`'s `the_real_central_answers` (`WEEP_MAVEN_ONLINE=1`; "For the
  owner", 49). Nothing on Windows or macOS (`docs/platform-checks.md`, "Java and Kotlin");
  the workspace type-checks for Windows (`tools/windows/cross.sh check --workspace
  --all-targets`).

### What was seen

By `xprobe.py` on displays 610 to 624, scale 2, the fixtures the lanes made (a Gradle project
`g5` and a Maven one `m5` with the same JUnit 5 class of nine tests, four failing by design;
a Kotlin Gradle project `gkt`; lone `.java` files).

| Surface | Fleet skin | tui skin |
|---|---|---|
| Gradle's tests from the gutter and from the offered row "All tests in g5": the tree (nested class, a parameterized test's invocations, display names), 4 failed, 4 passed, 1 ignored; a failure's expected and actual | seen | seen |
| Maven's tests the same way through Surefire | seen | seen (lane C) |
| One test (`gradle test --tests demo.CalcTest.doubles`; `mvn test -Dtest=demo.CalcTest#doubles …`), Rerun failed | seen | Rerun failed seen |
| The offered rows written on Edit as Fleet's rows: `"type": "gradle"`, `"tasks": ["test"]`; `"type": "maven"` | seen | not looked at |
| **Run with Coverage, Gradle**: the Coverage tool's table (Calc.java 3/5 60%), the gutter's stripes with a partial line | seen | seen (the words' line cut at the tool's width) |
| **Run with Coverage, Maven** | seen | seen |
| The build tools' trees: Gradle's tasks by group and dependencies, Maven's lifecycle; a task and a phase run from their rows; Reload project ("Tasks 35" from Gradle's own list) | seen | seen |
| A build's error in Problems: Gradle's `javac` line (source `gradle`), Maven's (`maven`, with its column), each opening its place | seen | seen |
| A lone file run (`java Hello.java`): javac's error in Problems under `javac` | seen | not looked at |
| A Kotlin `main` run through the init script's `MainKt.main`: its tab with Kotlin's icon, a Java `main`'s with Java's | seen | the run seen |
| `choose-jdk` as "Select JDK" in Actions, opening the selector | seen | not looked at |
| Settings: "Automatically import project model when build script is saved", "Look up artifacts on Maven Central" | seen | not looked at |
| Debug a `java-source-run` row: the server's four steps in the run tab, the stop, Threads & Frames, a local after a step, the end | seen | seen (the stop, the frames, the locals) |
| Debug a `main` in a Gradle project (`gradle run --debug-jvm`, attached at "Listening") | seen | not looked at |
| Debug one Gradle test from its gutter icon (`gradle test --debug-jvm --tests …`) and from the Tests tool's button (`debug_one`: `gradle :test --debug-jvm --tests …`) | seen, both | not looked at |
| Debug a `maven-run` row (launched by java-debug from `target/classes`) | seen | not looked at |
| **Debug one Maven test** (`mvn test -Dtest=demo.CalcTest#doubles … -Dmaven.surefire.debug`), from its gutter icon and from the Tests tool's button | first never attached; **after the fix seen, both**: the stop on the line, the frames, `this`, the end with BUILD SUCCESS | after the fix seen: the stop, the frames, the end |
| The refusals: a Gradle row that runs `build`, a Maven row that runs `compile` ("Cannot debug", with why) | seen | not looked at |
| No java-debug jar: the card with what it is, where it comes from and "Install into WEEP's folder" (not clicked: the network) | seen | seen |
| The Kotlin server in the app on a Gradle project with a wrapper: hover, a type error and its going, go to declaration across files, completion of a member, a test library's hover (the class path resolved offline) | seen | the hover seen |
| The Kotlin server on the same project **without a wrapper** | nothing but syntax: "Left" | not looked at |
| "Download dependencies" from a Gradle row's menu (`gradle weepResolve …`), JDT LS' "Projects updated" in its log after it | seen | not looked at |
| The debuggee's and a clicked run's JVMs without the guard, the servers' with it (read from `/proc`) | checked | (the same processes) |

**Maven's test under the debugger, after the fix** (the second build, displays 617 and
618): the run tab reads `Eclipse JDT LS: vscode.java.startDebugSession`, the `mvn` line,
Maven's output down to `[INFO]  T E S T S`, then `java-debug at 127.0.0.1:<port>`, and only
then Surefire's own `[INFO] Listening for transport dt_socket at address: 5005` (it passes
the fork's line on once the fork talks to it, which is after the debugger let it go: why
waiting for the line could never work). With no breakpoint the session attaches and the test
runs through. The forked JVM's `JAVA_TOOL_OPTIONS` held nothing of the guard.

Not seen at the join, in either skin: the java-debug install's click (the network), hot code
replace (lane D saw it), `weep.jvm-attach` (lane D saw it in both), `maven.home` and
`maven.user.settings` taking effect on a screen (tested as lines), `gradle.autoImportOnSave`
off taking effect (tested as the setting JDT LS is given), a wrapper whose distribution is
not downloaded named in the tree (lane E saw its own), anything on Windows or macOS.

### The quiet test

`tools/fleet-probe/quiet.py`, the baseline `bfc6518`'s release build against the join's, all
59 scenes with WEEP steps on the Fleet fixture under `strace`, with a JDK, `gradle`, `mvn`,
`jdtls`, `kotlin-lsp` and `kotlinc` on `PATH` for both: every play ended well, and **the two
builds started the same programs with the same command lines in every scene** (`.cargo-wrapped`,
`bash`, `cargo`, `clear`, `dircolors`, `git`, `harper-ls`, `less`, `ps`, `rust-analyzer`,
its proc-macro server, `rustc`, `seq`, `sh`). No `java`, `gradle`, `mvn`, `jdtls`,
`kotlin-lsp` or `python3` was started in any of the 118 traces; nothing was written to the
scratch home but the terminal's history, and nothing to a Gradle home. Of 425 shots a
build 379 are equal to the pixel; the 46 others were each looked at: 22 the fixture's own
path in a terminal prompt or tooltip, 8 `main`'s folded Markdown link since `bfc6518`, 8 the
Settings list longer (its scroll bar's thumb; the pack's one row, "Look up artifacts on
Maven Central", is in none of them), 3 the Plugins page ("Bundled 13" for 11: Go's and this
pack's rows), 1 rust-analyzer's colours not yet in, 4 the caret's blink (5 scenes played
again: the same or the other way round). The binary: 159.2 MB before, 169.3 MB with the pack
(the C# join's tree is in the second number too).

**A `pom.xml` alone and a `build.gradle` alone** (with a `gradle.properties`), by hand under
`strace` (`execve`, `connect`): WEEP started `git rev-parse` and nothing else; every
`connect` was a Unix socket (the display, the bus); no Java item in the status bar, no run
icon, hint or offered row, the Run popup empty but for its Edit row, no action of the pack
in Actions ("Select JDK", "Reload Changed Classes", nothing of Gradle, Maven or tests), no
build tool's tool, Tests or Coverage in the tools' list. An empty `A.java` made beside the
`build.gradle` while WEEP ran: the status bar's "Java 21.0.13.1" within seconds (read from
the JDK's `release` file, no `java` started) and "Gradle and Maven" in the tools' list.

### The owner's home

The join wrote nothing into the owner's real home, and neither did its passes (each JVM had
`-Duser.home` in scratch; `~/.m2`'s time stamp was the same before and after the quiet test,
`~/.gradle` does not exist). **The earlier lanes of the day did**, before the rule that a
JVM's home is the account's and not `$HOME` was known to them; found by the lanes' own
reports and left as they are for the owner ("For the owner", 9):

- `~/.m2/repository` (98 MB): a lane's Maven ran with the real `user.home`. Lane E then
  **read** it to prime its offline repository (a copy into its scratch).
- `~/.eclipse/592496987_linux_gtk_x86_64`: JDT LS' own configuration area, from a start
  without `-Duser.home`.
- `~/IdeaProjects/IdeaHome`: the IDEA probe's.

Nothing was added to them or deleted from them by the join, and nothing read. The owner had all
three removed later that day ("For the owner", 9).

### The leftovers, 2026-12-24

The lane `jvm-left` took the list below as it stood on 2026-12-22 and closed what could be
closed well. The owner's 49 points were not reopened.

**Built.**

- **The daemons' registry with white space in the cache's path**
  (`weep_toolchain::jvm::registry_option`, `quoted`). HotSpot reads quotes in
  `JAVA_TOOL_OPTIONS`: a run between `"` or between `'` is one word, the quotes dropped, and
  runs join. So the option is one word on every system now, each run of its text in double
  quotes and a `"` of the path in single ones. An `@argfile` there is no way: the JVM says
  "Unrecognized option: @file" and does not start (`-XX:VMOptionsFile=` would do, and is
  not needed). Tried on OpenJDK 8u514, 11.0.33, 17.0.21, 21.0.13 and 25.0.5 by hand; the
  test `a_real_jvm_reads_a_registry_folder_with_white_space` runs the JDK on `PATH` with
  folders named `a b`, `o'brien`, `say "x"` and `it's "a  b"`, the hosts file and a user's
  own option beside it, and checks that an `@file` is refused. `weep-lsp`'s live Gradle
  import now keeps its cache in a folder `weep cache`. OpenJ9 was not run (Semeru's binary
  did not start on this machine).
- **Maven test debugging's port** (`weep_dap::jvm`: `forked_debug_options`,
  `forked_debug_port`, `free_port`; the app's `debug_jvm.rs`, `maven_debug`). A row's own
  `-Dmaven.surefire.debug=<options>` (or `-Dmaven.failsafe.debug=`) stands and its
  `address=` is the port waited on; one that names no port is refused in words. A row with
  none gets WEEP's own `-Dmaven.surefire.debug=-agentlib:jdwp=…,address=localhost:<port>`
  with a free port asked of the system, so two sessions run side by side and a busy 5005
  no longer matters. The port is asked for at every start (`Prelude::renewed`), Rerun's too:
  the first one may be another program's by then. Failsafe's switch is used when the row's goals run integration tests
  alone (`failsafe:integration-test`, or a phase from `integration-test` on with `-Dit.test=`
  and no `-Dtest=`). A Gradle row is as before (`--debug-jvm`, its "Listening" line).
- **Stop ends what the session started** (`debugger.rs`, `StopEnds` and `stop_ends`, no
  language named): a session that started a process that runs on beside it (a `Prelude`
  whose line or port gave the attach: a Gradle or Maven build, .NET's test host) ends that
  process, with all it started, on Stop. Stop and Restart stay offered, in the run tab and in
  the Debug tool, while that process runs on after its debuggee has ended (a reactor's later
  modules): the Debug tool then says "Process finished; its run goes on"
  (`DebugSession::running`). A session with no such process is as before: an
  attach from `weep.jvm-attach`, `weep.go-attach` or the attach popup only detaches.
- **The build tool's tab is named for the projects found** (`pack::titled_build_tools`,
  a plain function; `workspace/cargo.rs` asks it for the tab's, the chooser's and the
  actions' titles): the tools one of whose manifests was found, in the table's order; all
  of the tools present while none is found yet, as before. A Gradle project is "Gradle"
  whatever else its report folder holds; Cargo's and npm's cases are tested beside it.
- **The Kotlin server's failed Gradle import is said once**, from its `window/logMessage`
  ("Could not install Gradle distribution from '<address>'."), through the `kotlin-lsp`
  row's `logged` entry in `packs/jvm/languages.toml`: a warning card, kept whole, naming
  the address and the ways out (the Gradle tool's "Download the wrapper's Gradle",
  `weep.jvm.network`). `weep_lsp::servers::logged` now reads a message of several lines
  line by line (the server's message is a stack trace with the line inside it); a row's
  said line that is no restore offer is a card of its own (`smart/projects.rs`; the .NET
  restore link moved behind `workspace/dotnet.rs`' `offer_restore`).
- **A lone file's `javac` line is a link**: the `java` row's `output_links` reads
  `<file>.java:<line>`, and the run tab opens it against the step's folder.

**Tested.** OpenJDK 21.0.13, Gradle 8.14.4, Maven 3.9.12 with Surefire 3.2.5, JDT LS 1.58.0,
java-debug 0.53.2, kotlin-lsp 271.4960.0, all offline, every JVM's home a scratch folder.
The real Surefire test (`the_real_surefire_waits_for_its_debugger_on_the_port_it_is_given`)
holds 5005 itself, gives the fork a free port, finds it listening after the tests' banner,
speaks JDWP's handshake to it and lets it run: one test passes, exit 0. `weep-lsp`'s four
live JVM tests pass with the spaced cache. Plain functions: the quoting, the ports, Maven's
switch per row, `stop_ends`, the title, the Kotlin line (the message recorded from the live
server), the link's form. `tools/windows/cross.sh check --workspace --all-targets` passes once the C compiler is given
MinGW's pthreads headers (`CFLAGS_x86_64_pc_windows_gnu=-I<pthreads>/include`); the
script sets that itself since (`docs/platform-checks.md`).

**Seen** (headless, the debug build; fleet unless said):

- The wrapper rule: a Gradle project whose wrapper asks for 8.7, not downloaded. The tab is
  "Gradle" in both skins; the note under the tree reads "gradle from PATH; this project's
  wrapper asks for Gradle 8.7, not yet downloaded" (cut at the tool's width in tui); the root
  row's menu holds "Download the wrapper's Gradle" in both skins, and it starts
  `gradlew --version` in a run tab; a run from the tree says the line with "(the build
  tool's “Download the wrapper's Gradle” downloads it)" first in its tab, both skins.
- Maven: a test debugged from the gutter's menu stopped at its breakpoint; the fork waited
  on `localhost:46581`, nothing on 5005. Stop ended `mvn` and the fork; the tab shows the
  failed mark. Gradle the same: Stop ended the client and the test worker, the daemon
  stayed idle as Gradle's daemons do.
- A reactor of two modules (`pack-fixes`, 2026-12-24, Maven 3.9.12 offline): the first
  module's fork ended and the second's waited for a debugger. Rerun in the run tab (fleet)
  went from port 42297 to 38377 and attached; Stop there, and the Debug tool's Stop in tui,
  ended `mvn` and the waiting fork.
- `java Bad.java` from the run icon, tui: "Bad.java:3" underlined in the tab.
- The Kotlin card in the Notifications popup, whole, with Gradle's address in it.
- A cache path with a space (`xp space/…/gradle-daemons`): JDT LS and the daemon it
  started both carry the quoted option, and `gradle-daemons/8.14.4/registry.bin` is there.

**Not seen or not run**: the Kotlin card and the debug stops in the tui skin; the link in the
fleet skin; Failsafe live (the plugin is not in the offline repository: its switch is tested
as a plain function alone); .NET's test host ended by Stop (no offline NuGet here: the rule
is the common one, tested with a plain process); `weep.jvm-attach` after the change (its
session has no process of its own, by `stop_ends`' test); Windows and macOS.

### Left

For the pack as it stands. The lanes' own lists ("Left" in each rung's section) still hold
where the join and the leftovers' pass did not change them.

- **Windows and macOS**: nothing run there (`docs/platform-checks.md`, "Java and Kotlin").
- **Kotlin**: no debugger (decision; "Rung 4"). **The Kotlin server on a Gradle project
  without a downloaded wrapper** still gives syntax help alone (it wants a Gradle
  distribution of its own choosing, which the guard stops), now said once with the ways
  out. The card says to restart WEEP: nothing imports again while it runs. The server also
  writes `~/.java/.userPrefs/jetbrains` and its index (some 300 MB a project) into the
  user's cache folder, and looks for an update of itself a minute after its start (stopped
  by the guard).
- **One project's failed import fails them all**: in a folder holding a Gradle project and a
  Maven one, the Maven import failing (offline with a plugin missing from `~/.m2`) left
  every Java file of both "a non-project file", said only as JDT LS' problems in `pom.xml`.
  JDT LS' own behaviour; WEEP says nothing more.
- **The wrapper rule's cost** ("For the owner", 39): `PATH`'s own version is not said (WEEP
  does not run `gradle --version` to learn it).
- **Maven test debugging attaches to the first fork**: in a reactor of several modules a
  later module's fork waits on the same port with no one to attach (Stop ends the build, also once the first fork is gone).
  Failsafe's switch was not run live.
- **A debugged test does not fill the Tests tool** (its run is the session's run tab). Not
  small: the tool owns the process it reads, so it would need a run fed from outside, the
  init script (Gradle) or the XML reports at the end (Maven) on the debug line, and a rule
  for Rerun and Stop over a process that is the session's.
- **Rerun failed keeps the count of the first run** ("9 tests" with the passed rows kept):
  the count is of the rows the common tree keeps, for every language; a rule for the tree,
  not for this pack.
- **A debug session's run tab** opens no relative link (its step has no folder of its own).
- **The run tab cuts a long command line** at its width, as Fleet's does (the init script's
  path hides a Gradle line's task); since 2026-12-24 the cut row's tooltip says the whole
  line. Notification cards can cover the Debug tool's buttons until dismissed. An ended
  session stays in Processes while another one runs (once every session has ended the list
  empties, as Fleet's was recorded with its one session; Fleet with several is not recorded,
  so this is left as it is). Common code, noted by the passes.
- Reloaded Gradle tasks are per window: a new window reads the scripts' plugins again until
  its own Reload.
- **Not built**: the JDT LS install on a click (decision 9); the Maven effective model;
  Fleet's "Show Gradle / Maven project auto-import widget"
  (a row in Settings; this pack does nothing with it); rung 6 (candidates in "Rungs").
- **Not run**: the real Maven Central; OpenJ9's reading of a quoted `JAVA_TOOL_OPTIONS`.
- **For the owner, from the leftovers' pass**: Stop's rule is common, so a .NET test's
  `dotnet test` is ended at Stop too (before, when its session was dropped); the Failsafe rule above; the card's "Then
  restart WEEP"; the tab named for every tool present while no project is found.

### For the owner

One list for the whole pack, at "Decisions", "For the owner": 49 points, each a choice made
with the owner away and standing as built. The join's own are 39 to 49; the three it most
wanted an answer to were **39** (which Gradle or Maven starts; answered by the owner on
2026-12-22: the wrapper only once downloaded, as built, now said, with "Download the
wrapper's Gradle"), **9** (what the day's earlier lanes left in the real home)
and **49** (the Maven Central test and the user agent). Of the lanes' points the weightiest
remain 1 (the Kotlin server), 3 (imports that run build scripts by default), 27 (the pinned
java-debug jar and its source); 10 (the detected JDK applied without a choice) was decided
by the owner on 2026-12-22: as the .NET SDK, nothing applied until chosen.

## Ids

WEEP's own, in `docs/weep-ids.md` ("The Java and Kotlin pack"). Rungs 0 and 1: the pack id
`jvm`; the icons `weep/file-java`, `weep/file-kotlin`, `weep/file-groovy`; the settings key
`weep.jvm.network`; the prefix `weep.jdtls`; the server-row field `network_key`; the
environment families `jvm` and `jvm.online`. Rung 2: the kind `jdk`; Fleet's `java.runtimes`
and `java.terminal.addJavaToolchain` read; the cache folder `gradle-init`, the init script
prefix `run-main` and its task `<Class>.main`. Rung 3: the runners `gradle-test` and
`surefire`, the init script `weep-gradle-tests.gradle` and its `##weep-test` lines, the system
property `weep.jacoco.xml`, the row names `(class failed)` and `All tests in <project>`. Rung
4: the run.json type `weep.jvm-attach`, the adapter name `java-debug`, the server-row field
`bundles`; Fleet's `java.debugger.reloadClassesAfterCompilation` and
`debug/reload-changed-classes` read and bound. Rung 5: the build tool names `gradle` and
`maven`, the row field `more_build_tools`, the key `weep.maven.registryLookups`, the cache
folders `maven-central/` and `gradle/`, the init script's tasks `weepTasks` and `weepResolve`;
Fleet's `maven.home` and `maven.user.settings` read. The join: Fleet's `choose-jdk` bound and
`gradle.autoImportOnSave` read; the cache folder `gradle-daemons/`; the Problems source
`javac`. The leftovers: nothing new under `weep.`; the `java` row's `output_links` and the
`kotlin-lsp` row's `logged` (fields the table had). For the tests: `WEEP_TEST_JDK`, `WEEP_TEST_JVM_DEPS`, `WEEP_TEST_KOTLIN_PLUGIN`,
`WEEP_TEST_GRADLE_USER_HOME`, `WEEP_TEST_MAVEN_REPO`, `WEEP_TEST_JAVA_DEBUG_JAR`,
`WEEP_MAVEN_ONLINE`.

## Left

"The join", "Left", is the list for the pack as it stands; each rung's section keeps its own.
In short: rung 6; Kotlin's debugger; Windows and macOS; the Kotlin server's import on a Gradle
project without a downloaded wrapper (said, not mended); a debugged test in the Tests tool;
the owner's 49 points ("For the owner"). From the probe: Maven in IDEA
(the probe's gap) and vscode-java-test were not looked at.

## Out, and why

Android, Kotlin Multiplatform, Amper, the frameworks, JPS, the profiler, the project model and
its dialogs: lists B and C above.
