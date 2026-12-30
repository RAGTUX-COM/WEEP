# Databases: what WEEP takes from DataGrip

Started 2026-12-02 with a probe of JetBrains DataGrip; steps 1 and 2 built 2026-12-03, steps 3
to 8 on 2026-12-06. This is the record of the databases pack (`docs/roadmap.md`, "The packs",
entry 2): the plan, the decisions, the files and what each owns, each step's status and what is
left of it, what was seen on a screen, and what is out and why. Keep it current: a step that
gains or drops something says so in its own section below, and a surface seen on a screen
changes its row in "What was seen" and nothing else.

## Sources

- **The DataGrip probe**, outside this repo at `../jetbrains-probe/datagrip/` (start with
  `reports/00-synthesis.md`). DataGrip 2026.3.0.1 (build 263.7307.336), 2026-12-02, three
  lanes: two static (`01-db-core.md`: data sources, drivers, introspection, the explorer,
  sessions, settings, actions; `02-sql-grid.md`: the console, the SQL language, the grid,
  import and export) and a live one on SQLite, DuckDB and a scratch PostgreSQL server
  (`live.md`). It records behaviour: defaults, statements sent, what is drawn where. Where the
  live lane saw something, it wins over the static reports. Its `help/` and the screenshots
  under `live/` are JetBrains' copyrighted material: read them, never copy text or images from
  them into this repo (rule 6 of admission: behaviour from the probe, looks from Fleet).
- **The driver crates and the databases themselves.** `rusqlite` 0.43 (MIT; SQLite compiled
  in), `duckdb` 1.20001 (MIT; its bindings only, over DuckDB 2.0's library loaded at run time,
  decision 11), `tokio-postgres` 0.7 (MIT or Apache-2.0). Each claim the pack stands on was checked in the crate's source or
  against the engine, and every library test runs the real engine (PostgreSQL's on a scratch
  cluster, below).
- **Other clients**, checked 2026-12-06 by a web search of DataGrip's help for 2026.3,
  Microsoft's PostgreSQL extension for VS Code, SQLTools' settings and VS Code's API reference
  ("Checked against other clients", below).
- **Fleet 1.48** has no data source, connection, SQL execution or grid id, key or file. Every
  id of the pack is WEEP's own (`docs/weep-ids.md`, "Databases").

## The one fact that sorts everything

No server gives any of this. DataGrip is a JDBC client: drivers are Java archives run in a JVM
per connection, what a database holds comes from its own catalog queries per DBMS, and SQL is
understood by its own parser and resolver per dialect. So nearly all of the pack is native work
that stands alone, on Rust drivers and each database's own catalog, and what needs JDBC is out.
The cost is breadth, not depth: DataGrip covers 29 DBMSs and 35 dialects; WEEP does three
databases well. All eight JetBrains IDEs bundle these tools (`DatabaseTools` with
`grid-plugin`), so every later pack gains from them. The pack needs nothing of M11 or M12 and was
built beside them, straight after M10.

## Decisions

1. **SQLite, PostgreSQL and DuckDB** (the owner's, 2026-12-02). DuckDB over MySQL: it is
   embedded, reads CSV and Parquet, and can attach the other two and join across them. MySQL
   (with MariaDB) came fourth, on 2026-12-20 ("Step 15: MySQL").
2. **No password in a file** (the owner's, 2026-12-02). Neither connection file holds one. A
   password is kept in the system's keyring, and asked for each time where there is none. One
   found in a hand-written file (a URL, `properties`) is reported, kept out of what WEEP writes
   and never handed to a driver.
3. **The console is a plain `.sql` file** in the workspace attached to a connection (the
   owner's, 2026-12-02). None is kept in WEEP's config folder or opened unasked, as DataGrip's
   are.
4. **Quiet** (the owner's, 2026-12-02; rule 4 of admission). No connection is opened and
   nothing is read from a database until the user asks. DuckDB is told not to install extensions
   by itself (`autoinstall_known_extensions`), since a statement naming a URL or another
   database would otherwise download one unasked. What makes the tools show is under "What makes
   the tools show".
5. **Driver crates per database** (2026-12-03, by checking): step 7 needs each result column's
   origin table, so the driver layer was chosen for it ("Before step 2", below).
6. **Editing only where the row's key is known** (2026-12-02, from the live probe). DataGrip also
   edits a join's rows keyed by a column's old values, unwarned; WEEP does not.
7. **SQL's syntax errors are not problems** (2026-12-06). The grammar is one dialect and fails
   on much valid SQL ("SQL as a language", below); the database says what is wrong when a
   statement runs.
8. **Submit follows the connection's mode** (2026-12-06; step 7). `transactions: auto`: the
   pending statements run in one transaction that is committed. `manual`: they run inside the
   open transaction, left to Commit and Roll back.
9. **Ids**: all WEEP's own, under `weep/` and `weep.`; a driver's name is DataGrip's driver id
   (`sqlite`, `postgresql`, `duckdb`), so its data sources can be imported by name.
10. **Sizes and colours** are existing metrics and theme tokens wherever they can be; Fleet's
    themes have no table keys. Every new constant is an estimate in `docs/fleet-probe.md`, "The
    database tools (WEEP's own, 2026-12-06)". No DataGrip size, colour, word or picture was
    taken.
11. **DuckDB is a library loaded at run time** (2026-12-13, for the binary's size). Compiled in,
    DuckDB was some 49 MB of the Linux release binary, so v0.7.0 left it out (a feature, off).
    Now the `duckdb` crate is built with `loadable-extension`, which sends each of its calls
    through a table of function pointers, and `weep-db/src/library.rs` fills that table from a
    libduckdb of DuckDB 2.x by the functions' names (`duck_api.rs`, the 548 of the C API's
    extension table) and hands it to the bindings once a process: `duck.rs` and the session
    are the code they were. Looked for in this order: the system's (Linux's loader by name,
    never the current folder; on macOS `DYLD_LIBRARY_PATH`, `/opt/homebrew/lib`,
    `/usr/local/lib`; on Windows the absolute folders of `PATH`), the folder of WEEP's own
    executable, then WEEP's folder (`libraries/duckdb/2.0.1/` in its config folder). A library
    is taken only when it says it is DuckDB 2.x and has every function of the table. Without
    one a connect fails with `ErrorKind::Missing` and what was looked for and where, and the
    workspace says "DuckDB is not installed" with "Install into WEEP's folder": on that click
    only (rule 4) DuckDB's pinned release archive for the system (`install.duckdb.org`, the
    archive the crate's own pin names: 19 to 41 MB) is downloaded, checked against its size and
    SHA-256 and unpacked there, as weep-dap's js-debug is; the next connect loads it. The
    bindings bring Arrow (Apache-2.0) into the binary; DuckDB itself is MIT.

## The revisit: DataGrip for VS Code as the reference (2026-12-20)

On 2026-12-20 the owner took JetBrains' DataGrip extension for VS Code (`JetBrains.datagrip-server`,
0.0.247, a public preview) as the pack's reference in place of the DataGrip IDE. The extension runs
a DataGrip of its own (a Java runtime and DataGrip's libraries, some 1 GB) as a language server
behind VS Code's views; WEEP takes its behaviour, never that engine, and keeps its own Rust drivers.
It was read from its manifest, readme and bundled skills as installed (no code decompiled); the
same rule as the probe holds: behaviour, never its words, icons or sizes.

What it adds over what WEEP had, each a step below:

11. **The reference** is the extension. Where it and the DataGrip probe differ, the extension wins.
12. **A connection form** (the owner's, 2026-12-20). Create and edit a connection in a form, not
    only in the file. The form is an editor tab, never a modal dialog; it writes the same two
    connection files (the shared one and its `.local` twin), so the file stays the truth and a
    hand edit shows in the form. A password typed in it goes to the keyring, never to a file
    (decision 2 holds).
13. **An MCP server for agents** (the owner's, 2026-12-20). The database tools offered to an agent
    (connections, schemas, objects, a table's preview, run, fetch and cancel, export, import),
    each gated by one of four permissions: read schema, write schema, read data, write data, each
    allowed, asked or denied, asked by default. A password never passes through it. Quiet as ever
    (decision 4): off until the user turns it on.

14. **The steps' own choices, as built** (the owner's, 2026-12-20). Each step's section below
    names the choices its lane made (where a result shows, what is kept, what an agent may do);
    the owner accepted all of them as built, among them an agent's statements running in the
    connection's one session (so its `COMMIT` is the user's too in manual mode), history leaving
    out any statement that names `password`, and a typed password kept at Save.

### Revisit steps, in the owner's order (small first)

| # | Step | State |
|---|---|---|
| 9 | Open DDL of an object; Reveal in the Database tool from a name in a SQL file | Built 2026-12-20 |
| 10 | Run the whole file when the caret is in no statement (a setting); inlay hints with column names (`INSERT … VALUES`, `SELECT *`, set operations, joins) | Built 2026-12-20; the joins' hints 2026-12-22 ("Step 17") |
| 11 | Query history (what each connection ran, searchable, run again) | Built 2026-12-20 |
| 12 | The connection form (decision 12); import of connections from DataGrip, a folder and the clipboard; copy and paste of a connection | Built 2026-12-20 (below, "Step 12") |
| 13 | Parquet and XLSX files as tables; import of a file into a table (column mapping, the table made when missing); export as SQL `INSERT`s and other formats | Built 2026-12-20 |
| 14 | The MCP server and its permissions (decision 13) | Built 2026-12-20 (`weep-mcp`, `workspace/mcp.rs`); the history and import tools, and the run with a client in the app's terminal, 2026-12-22 ("Step 17") |
| 15 | MySQL and SQL Server | MySQL and MariaDB built 2026-12-20 ("Step 15: MySQL"), MariaDB seen on screen 2026-12-22; SQL Server dropped by the owner on 2026-12-22 |
| 16 | Encrypted connections (TLS) for PostgreSQL, MySQL and MariaDB; SSH tunnels; their fields in the form and the importers | Built 2026-12-22 ("Step 16: encrypted connections and SSH tunnels") |
| 17 | The leftovers of 2026-12-22 | Built 2026-12-22 ("Step 17"); joined with step 16 the same day ("The two lanes joined") |
| 18 | The query plan as a tab of the Query Output, statement parameters | Built 2026-12-27 ("Step 18: the query plan and parameters") |

## Steps and files

| # | Step | Library (no gpui, `crates/weep-db`) | App side (`crates/weep/src`) | State |
|---|---|---|---|---|
| 1 | The connection file | `connections`, `url`, `secrets` | `database_store.rs`, `workspace/databases.rs` | Built 2026-12-03 |
| 2 | Drivers and connecting | `session`, `value`, `sqlite`, `duck`, `pg` | `database_store.rs` | Built 2026-12-03 |
| 3 | Introspection and its cache | `catalog`, `cache`, `introspect` in `sqlite`, `duck`, `pg` | `database_store.rs` | Built 2026-12-06 |
| 4 | The explorer | | `database_tool.rs`, `workspace/databases.rs` | Built 2026-12-06 |
| 5 | The console | `script`, `log`, `session` (manual transactions, kept results) | `workspace/console.rs`, `query_output.rs` | Built 2026-12-06 |
| 6 | The grid, read-only, and CSV files | `grid`, `csv` | `data_grid.rs`, `workspace/tables.rs` | Built 2026-12-06 |
| 7 | The grid's editing | `edit` (DuckDB's parse read in `duck`) | `data_grid.rs`, `workspace/grid_edits.rs`, `query_output.rs` | Built 2026-12-06 |
| 8 | Completion and the first inspections | `complete`, `inspect` | `workspace/sql_complete.rs` | Built 2026-12-06 |
| | SQL as a language (for the console) | the bundled pack `packs/sql` (`sql`, `csv`, `tsv` rows, read into `weep-lang`; `docs/plugins.md`), `weep-syntax` (`tree-sitter-sequel`) | | Built 2026-12-06; rows a pack since 2026-12-19 |

### What each file owns

`crates/weep-db` (`Cargo.toml`: `rusqlite` with `bundled`, `column_metadata` and
`column_decltype`; `duckdb` with `loadable-extension` and no default features, its library
loaded by `library`; `tokio-postgres` with a tokio runtime on the session's own thread;
`mysql_async` with rustls on ring; `rustls`, `tokio-rustls` and `rustls-native-certs` for
encryption, step 16):

- `tls`: an encrypted connection for PostgreSQL and MySQL (step 16): the modes, the roots, the
  client's certificate, the handshake's checks and their words; `ssh`: a tunnel by the system's
  `ssh`, the host key question and its answer, WEEP's executable as `SSH_ASKPASS`.
- `library` and `duck_api`: DuckDB's library found, checked and loaded, its functions handed to
  the bindings; the pinned release per system and its install into WEEP's folder (decision 11).

- `connections`: the two files and their twin pair in WEEP's config folder, parsed with unknown
  keys kept and written with only what differs from the default; what a connection resolves to
  for a driver (`Target`); `SharedFile::problems` and `leaks` (a password found).
- `url`: libpq's URI (`postgresql://`, `postgres://`), `sqlite:` and `duckdb:`, each also with
  `jdbc:` in front; a password cut out of the text.
- `secrets`: the keyring's name for a password (`weep://connection/<id>`) and the two decisions
  round a connect (`Step`, `Keep`). The keyring itself is gpui's credentials.
- `session`: one `Session` over the three drivers and a `Worker` owning one on its own thread,
  answered through `poll`; connect, statements, cancel, close, the keep-alive query, the idle
  disconnect, manual transactions, notices as events, results kept for their later pages.
  `sqlite`, `duck` and `pg` are its private drivers.
- `value`: typed values, a result's columns with each one's origin table, an error with the
  database's code and, where it gives one, its place.
- `catalog`: what a database holds, the same shape for the three; `cache`: the catalog as one
  JSON file per connection under `db-cache/` in WEEP's config folder.
- `script`: a text split into statements per dialect by a lexer of WEEP's own, the statement at
  the caret, a statement's kind; `log`: the output log's entries and words.
- `plan`: a database's `EXPLAIN` as one tree, whether a statement may be explained; `params`: a
  statement's parameters, a typed text's value, the statement with its values (step 18).
- `grid`: the data grid's model (cell text, widths, selection, copy, CSV export, a page's sort,
  paging); `csv`: a tolerant CSV and TSV reader that parses a page from its own bytes.
- `edit`: whether a result can be edited, the pending changes, the statements they become,
  their submit.
- `complete`: what the caret is in per dialect, the tables in scope, the items from the catalog;
  `inspect`: four inspections, silent unless sure.

`crates/weep/src`:

- `database_store.rs`: one store a workspace. Reads the four connection files (looking at them
  every 2 s), writes only the per-user file's `server` and `schemas`, owns a `Worker` per open
  connection, carries out the password decisions with gpui's credentials, holds the catalog and
  writes its cache, and is what the console and the grid run statements through (`run`,
  `run_kept`, `fetch`, `count`, `apply`, `commit`, `rollback`).
- `database_tool.rs`: the Database tool (right panel), the explorer tree.
- `workspace/databases.rs`: the store and the tool in the workspace, the `weep/database/*`
  actions of step 4, the password dialog, Open Connections File and its skeleton, Test
  Connection's notification, and the visibility rule (`shows`).
- `workspace/console.rs`: a `.sql` file on a connection: the status bar item and the
  connection list, runs, the gutter's run icons, the marks that follow edits, results and their
  pages, transactions and the questions before a close.
- `query_output.rs`: the Query Output tool (bottom panel): the log, the result tabs and the plan
  tabs, whose view is `plan_view.rs`.
- `workspace/query_params.rs` and `params_form.rs`: a run's parameters asked for (step 18).
- `data_grid.rs`: the grid's view in both skins, its cell editor and the marks of pending
  changes.
- `workspace/grid_edits.rs`: a result grid's table found from the catalog, its submit through
  the store, the questions before pending changes are dropped.
- `workspace/sql_complete.rs`: a SQL file's completion from its connection's catalog in the
  editor's popup, and the inspections as its problems.
- `workspace/tables.rs`: a CSV or TSV file as a table, and a grid's export to a file.
- `layout.rs`: `sqlConnections` (each SQL file's connection) and `databaseTree` (the tool's
  folds and selection) in `layout.json`.
- Icons, WEEP's own drawings: `weep/database`, `weep/table`, `weep/column`, `weep/key`,
  `weep/console`, `weep/last-page`.

## What makes the tools show

Rule 4 of admission, as built on 2026-12-06 (`shows` in `workspace/databases.rs`, tested;
`offered_tools` in `workspace.rs`; `offers_query_output` and `console_status` in
`workspace/console.rs`). The roadmap had it as "not written down"; this is it.

- **The Database tool and the `weep/database/` actions.** The tool is offered in the `+`
  chooser and Goto's Tools, and every action whose id starts with `weep/database/` is listed in
  Goto's Actions, only while the workspace holds one of:
  - a file whose last extension is `.sql`, `.sqlite`, `.sqlite3`, `.db` or `.duckdb` (case
    ignored; `shop.db.bak` does not count). The names looked at are the file index's (hidden
    files included; gitignored files and `files.exclude` left out) and the files in the
    workspace's root folder itself, read directly, so an ignored database file at the root
    counts; since 2026-12-22 (step 17) also a database file git ignores in the first three
    levels of folders (Rails' `db/development.sqlite3`), found by a short walk that runs only
    where the index shows nothing of a database (`ignored_database_file`: names only, at most
    2,000 entries, never into `node_modules`, `target`, `.git` and the like or a folder with a
    `CACHEDIR.TAG`);
  - the file `.weep/connections.json`, or `.fleet/weep.connections.json` where `.weep/` has
    none (read only, `docs/weep-ids.md`, "The workspace's own folder").

  It is looked at again whenever the file index is built (at open, and after WEEP creates,
  renames, moves or deletes a file) and whenever the store sees the connection files change.
  A connection in WEEP's config folder does not count, nor does the per-user
  `.weep/connections.local.json` (or Fleet's folder's) alone, nor a `.ddl`, `.csv`, `.tsv` or `.tab` file.
  A tool already in a panel is not taken out when the rule turns false; panels' tools are not
  kept in `layout.json`, so this lasts until WEEP quits.
- **Query Output** is offered once a statement was run, a table's rows were asked for, or a
  commit or rollback was sent in that window (`console.ran`), whatever the rule above says; it
  is not kept across a restart. Its action, `weep/database/output/jump-to-tool`, is under
  `weep/database/` and so hidden in Goto with the others while the rule is false.
- **A SQL file**, whatever the rule says. A SQL file is one the language table's `sql` row
  takes (`.sql` and `.ddl`); with the bundled pack `sql` disabled (`weep.packs.disabled`)
  there is no such row and a `.sql` file is still a console by its extension, as plain text
  (`.ddl` is then not one). The tools' rule above reads file names, not rows, so it is the
  same with the pack off. While one is the active editor the status bar shows its
  connection item ("No connection" where it has none). Its view gets completion (keywords alone
  without a connection) and the inspections (an `UPDATE` or `DELETE` without `WHERE` even with
  no connection). Ctrl+Enter runs there.
- **Run icons** sit on a SQL file's statements only while the file has a connection: the one
  chosen for it, else the only connection the store has (a workspace's or WEEP's config
  folder's).
- **A CSV file's table button** sits on any `.csv`, `.tsv` or `.tab` file's editor in the Fleet
  skin, whatever the rule says.
- **The grid's and the CSV table's actions** (`hidden` in `workspace/databases.rs`, tested
  over the real action ids): `weep/csv/*` is listed in Goto's Actions once the workspace holds
  a `.csv` or `.tsv` file, `weep/grid/*` once it holds one of those or the rule above is true.
  Until 2026-12-06 both were listed in every workspace, which the quiet test found.
- **Only Goto and the chooser are gated.** An action still answers from a user's keymap in a
  workspace with nothing of the pack (`weep/database/jump-to-tool` opens the tool), as M11
  recorded for `weep/tests/*`, `weep/cargo/*` and `weep/coverage/*`.
- **Nothing connects unasked.** A connection opens on Connect, Refresh, Test Connection, a
  double click or Enter on a closed connection's row, a statement run, a table's rows, or a
  Submit. The keyring is read only at a connect of a server connection whose `savePassword` is
  `forever`; a file database never touches it.

Seen on screen 2026-12-06, a scratch workspace per trigger: the tool and its actions show for
`migrations/001_init.sql`, `data/shop.sqlite`, `shop.db`, an empty `lake.duckdb`, the
connections file alone and a git-ignored `app.db` in the root; they do not for a CSV file alone
(its tab has the table button), a git-ignored `data/app.db` (until step 17, which made it
count, seen 2026-12-22 for `db/development.sqlite3`), a connection in WEEP's config
folder, or a `.sql` file outside the workspace opened with Ctrl+O (which still gets
"SQL  No connection" in the status bar). A connections file written from outside is seen within
two seconds (the store looks for it every two seconds, in every workspace); a `.sql` file
written from outside is not seen until WEEP's own next file operation or a restart, the file
index having no watcher (the Fleet base's limit, M11's language presence has it too).

### The quiet test (2026-12-06)

Run as scenes with `tools/fleet-probe/quiet.py`, as M11's: every scene on the commit before the
pack's app side (`a3d4717`), on the pack (`8dd3b2f`) and on the tree with the fix below, 325
shots a build, each compared with Fleet's shots taken anew that day (Fleet 1.48 offline through
`xprobe.py`; M10's were gone from the machine). The same `compare.py` verdict on all 325 between
`a3d4717` and the fixed tree: 41 pass, 152 differ, 113 without scans, 19 without a Fleet shot;
the 41 are M11's. 287 shots are equal to the pixel between the builds, the rest the fixture's
own path, the caret's blink phase, the process list and the moment Smart Mode's answers arrived.

- One leak found and fixed: Goto's Actions listed the grid's and the CSV table's 21 actions in a
  workspace with nothing for them (`rings`' `actions` shot); see the rule above.
- Under an execve trace the three builds start the same programs on the Fleet fixture (`git`,
  `cargo`, `rustc`, `rust-analyzer`, `rustup`, the terminal scenes' shells). In an idle session
  of 30 s `8dd3b2f` has the same threads, descriptors, children and config files as `a3d4717`,
  with no `db-cache/`, no worker thread and no keyring call: its whole trace is four failed
  opens of the connection files.
- A scene aimed at the places a row could leak (the `+` chooser, Goto's Tools, the right-click
  menus, both panels, Actions typed "database", "sql", "connection", "transaction") is equal to
  the pixel between the builds; Ctrl+Enter in a Rust file still inserts a line.
- Step 16 (2026-12-22, encryption and SSH tunnels), a reduced check, not `quiet.py`'s 325
  scenes: the release builds of `bfc6518` and of the lane opened side by side through `xprobe.py`
  on the probe fixture (no database file, no connection), each under `strace -f -e
  trace=execve,connect,openat`, 30 s idle. The same programs start (`git`, `cargo`, `rustc`; no
  `ssh`), the only `connect` of each is the stand-in session bus, and no file of a certificate,
  key or `~/.ssh` is opened that the base does not open too (`ca-bundle.crt` and `libssl` are
  git's, in both). Nothing of step 16 runs before a connect: the askpass answers only to
  `WEEP_ASKPASS`, the system's roots are read only by a connect that checks a certificate, and
  `ssh` starts only for a connection with `ssh`.
- Left, for the owner to judge: the status bar's connection item shows for a `.sql` file
  opened from outside the workspace, where the tool stays hidden; the two-second look for the
  connection files in every workspace; the actions answering from a keymap. (A database file
  git ignores below the root was the fourth: by plain use a defect, Rails ignoring its
  database by default, and since step 17 it shows the tools.)

## Ids of WEEP's own

In `docs/weep-ids.md`, "Databases (the pack so far)": the three file locations, the keyring's
name, `db-cache/`, `db-history/`, 30 actions under `weep/database/`, 26 under `weep/grid/`, 3 under
`weep/csv/` (as of step 18, 2026-12-27) and `sqlConnections` in `layout.json` (`rust_tool_ids_are_fleets_or_weeps_own` in `keymap.rs`
counts them). The keys inside the connection files are listed where they are read,
`crates/weep-db/src/connections.rs`. The pack's settings keys are `weep.database.*`, on the
Settings page under Tools, "Databases" (revisit step 10: the run outside a statement and the
four hint switches, and step 17's four join switches; step 11: `weep.database.queryHistory`), and under "Database Tools for
Agents" the MCP server's switch and its four permissions (step 14, from the user's own settings
only).

## Status

### Before step 2: the driver check (2026-12-03)

Step 7 needs each result column's origin table. Checked in the crates' sources, a run for
SQLite, DuckDB's own parse for DuckDB; PostgreSQL read, not run against a server at the time.

- SQLite, `rusqlite` with `bundled` and `column_metadata`: `Statement::columns_with_metadata()`
  gives the database, table and column of each result column. Run on joins, aliases, a view and
  a subquery: every plain column comes with its base table (through the view and the subquery
  too, `rowid` as the key column it is), an expression or a window function with none.
- PostgreSQL, `tokio-postgres`: `Column::table_oid()` and `Column::column_id()`, from the
  server's row description; the names are two catalog lookups.
- DuckDB, `duckdb`: no origin for a result column, in the crate or in DuckDB's C API (548
  functions). DuckDB does give its parse of a statement, `json_serialize_sql`: the select list
  and the tables in `FROM` with their aliases. So step 7 for DuckDB is a resolver of WEEP's own
  over that tree, editable only where it can be sure.

### Step 1: the connection file

**Built** (2026-12-03, `connections`, `url`, `secrets`). `.weep/connections.json` (until
2026-12-17 `.fleet/weep.connections.json`, still read where `.weep/` has none), meant
for version control: `id`, `name`, `driver`, `file` or `host`, `port`, `database`, or one `url`;
`options` (`readOnly`, `transactions`, `isolation`, `switchSchema`, `timeZone`,
`keepAliveSeconds`, `autoDisconnectSeconds`, `startupScript`, `autoSync`), `ssl`, `ssh`,
`properties`, `folder`, `color`, `comment`. Its per-user twin
`.weep/connections.local.json` (read over `.fleet/weep.connections.local.json`): `user`, `auth` (`password`, `none`, `pgpass`),
`savePassword` (`forever`, `untilRestart`, `never`), `schemas`, `server`. The same pair
(`connections.json`, `connections.local.json`) in WEEP's config folder for connections of no
workspace. The split is DataGrip's (`dataSources.xml` and its `.local` twin); the format is
WEEP's.

- A hand-written connection needs a name, a driver and a file or a host; WEEP gives the ones it
  makes an id, so a rename keeps the user's part and the password.
- Only what differs from the default is written, a file inside the workspace by its relative
  path, unknown keys are kept, a file is written beside and renamed over, and a file that does
  not parse is named and never written over. The Database tool shows each file's problems.
- A URL may stand for the fields: libpq's, `sqlite:`, `duckdb:`, each also with DataGrip's
  `jdbc:` in front.
- The keyring is gpui's (`cx.write_credentials`: the Secret Service, Keychain Services, the
  Credential Manager), so it costs no dependency. `secrets` holds the two decisions as tested
  functions: before a connect (a file database takes no password; the keyring read only for
  `forever`; otherwise ask), and after it (a typed password kept where `savePassword` says only
  after the server took it; with no keyring, `forever` asks each time and keeps nothing).

**Left.** No completion inside the connections file (the connection form of step 12 writes
it, decision 12). `folder` and `color` are read and ignored; so are `switchSchema` (no schema is set on a
session) and `autoSync` (the catalog is read again after every definition whatever it says,
`workspace/console.rs`). The local file is not put into `.gitignore` by WEEP. DataGrip's
`dataSources.xml` is imported since step 12.

### Step 2: drivers and connecting

**Built** (2026-12-03, `session`, `value`, `sqlite`, `duck`, `pg`). One `Session` over the three
drivers and a `Worker` that owns one on its own thread and answers through `poll`: the connect
with Test Connection's facts (the database, its version, a small query's time), statements in
order with their time, cancel, close, the keep-alive query (`keepAliveSeconds`, unset none) and
the idle disconnect (`autoDisconnectSeconds`, unset never).

- A statement gives rows (typed values, each column's type name and, for SQLite and PostgreSQL,
  its origin table), a count of changed rows, or done. An error has the database's code, and
  PostgreSQL's its place in the statement.
- A page is `limit` rows and says whether there were more: DuckDB's result is streamed; a
  PostgreSQL statement that only reads is cancelled once the page is full, one that writes runs
  to its end.
- `readOnly`, `isolation`, `timeZone` and `startupScript` are applied at the connect;
  `~/.pgpass` is read as libpq reads it. A PostgreSQL connect times out after 10 s.
- PostgreSQL's socket is WEEP's own (`pg.rs` dials it and hands it to `tokio-postgres` through
  `connect_raw`); a cancel goes over a socket of its own.
- Tested with the real engines; PostgreSQL's test makes a scratch cluster and is skipped
  without `initdb` and `postgres` on `PATH` (seen on 17.12). DuckDB's tests run where its
  library is found as WEEP finds it, or with `WEEP_TEST_DUCKDB_INSTALL=1` against the pinned
  release installed through `library::install` (CI does), and are skipped without either.

**Left.** DuckDB's time zones need its ICU extension,
which is not loaded, so a `TIMESTAMPTZ` shows in UTC. DuckDB loaded at run time (decision 11,
2026-12-13): every DuckDB test of `drivers.rs` and `edit.rs` passed on Linux against DuckDB's
own 2.0.1 library installed by `library::install` from the pinned archive, and against one
linked from the bundled sources; the release archives of the other systems were downloaded and
pinned, and their libraries never loaded (macOS and Windows not run). On NixOS a downloaded
library finds no `libstdc++` (it says so); on Windows DuckDB's DLL may need Microsoft's C++
runtime, which WEEP's own exe does not (not checked). The install link and its notification not
looked at in a running app.

### Step 3: introspection and its cache

**Built** (2026-12-06, `catalog`, `cache`). One `Catalog` for the three databases: schemas (with
the database above them where there are two levels, known as `database:schema`, the spelling of
the connection's `schemas`), their tables, views, materialized views, virtual and foreign tables
with columns (type, not null, default, generated, comment), the primary key and unique
constraints, foreign keys with their actions, the indexes no constraint owns, checks, triggers,
the source where the database keeps one, and routines and sequences.

- `Session::introspect` reads it on the connection's own session (a second one would not see an
  in-memory database or a temporary table); a `Worker` queues it between statements; cancel
  stops it.
- SQLite: `PRAGMA database_list`, `table_list`, `table_xinfo`, `index_list`, `index_xinfo`,
  `foreign_key_list` and `sqlite_master`; an object that cannot be read (a view that no longer
  compiles) is left without that part; a table with a rowid says which alias no column hides.
  DuckDB: its `duckdb_*()` functions, attached databases included, macros as the routines.
  PostgreSQL: eight statements over `pg_catalog` however many schemas, every name spelled with
  its schema (DataGrip sent about 175).
- A schema is loaded or only named. With none chosen: every schema of a file database but the
  system's, and for PostgreSQL the ones on the search path (DataGrip selects only `public`).
  One schema is refreshed by reading it alone and laying it over what was known
  (`Catalog::refreshed`).
- The cache: `db-cache/<root, flattened>/<key, flattened>.json` in WEEP's config folder, never
  in the workspace; a file of another version or another connection is no cache. Tested with
  the real engines (PostgreSQL 17 on the scratch cluster).

**Left.** DataGrip's three levels (names only; all but sources; everything) are not built, a
schema being loaded whole or not at all. One table is not read again alone. Nothing knows without
a full read that nothing changed (SQLite's `PRAGMA schema_version`, PostgreSQL's `xmin`).
PostgreSQL's types (enums, domains, composites), extensions and roles are not read, and
partitions show as tables of their own. A SQLite CHECK is only in the table's source. DuckDB
gives no row id that stays, and a foreign key's schema only in its text. The system catalogs come
from the server when asked for, not from snapshots shipped with WEEP. The columns query names
`attgenerated`, which PostgreSQL has from 12 on (no older server was tried). A cancel in the
middle of a read is built and not tested.

### Step 4: the explorer

**Built** (2026-12-06, `database_store.rs`, `database_tool.rs`, `workspace/databases.rs`).

- **The store** reads the four connection files, owns a `Worker` per open connection, shows the
  cached catalog before a connect, reads the catalog after one and writes the cache after each
  read. It writes the per-user file, and only it, in two places: `server`, what the server said
  at a connect, and `schemas`, once the user loads a schema by hand (its row opened, or Refresh
  on it), so the choice lives on without the cache. Its own write is no change from outside.
- **The password**: a file database never touches the keyring; for a server `secrets` decides,
  and a refused password is forgotten (the keyring's too) and asked for again with the server's
  words, in Fleet's confirm dialog with a masked field and, where the password can be kept, a
  check box ("Save in the system's keyring" or "Remember until WEEP quits").
- **The tree**: connection (its state in the note: the database's name and version,
  "connecting…", or the database's own error), database where the catalog has that level more
  than once (DuckDB), schema (a schema only named marked so and read on its expand), the groups
  with counts (Tables, Views, Routines, Sequences), a table's parts (Columns, Keys, Foreign Keys,
  Indexes, Checks, Triggers) and their rows, in the file tree's row form. A right-click menu and
  the file tree's keys; a double click or Enter on a closed connection opens it, on a table or a
  view shows its rows (step 5). Right opens a branch, then moves to its first child.
  Left folds it or returns to its parent. In the Fleet skin, Collapse All keeps the current
  connection selected. More Actions holds the connections file, import and paste commands.
  The arrow at the end of a table or view row opens its data without changing which columns
  are expanded. Open Data is also in the row menu (Shift+F10). Hover over a column for its
  constraints, default and key roles, or over a connection for the server and link details.
  With no connections, click a driver to start a connection or move through the choices
  with the arrows or Tab, then press Enter or Space. The last two choices open the
  connections file or import from DataGrip.
- **Actions**: Connect, Disconnect, Refresh, Cancel, Test Connection (a notification: what
  answered and how fast), Copy Name, Copy Qualified Name (quoted, after its schema and DuckDB's
  database; a column after its table; a key, a check or a trigger has none; tested), Open
  Connections File (written only on that action where the workspace has none: a row per database
  file found, eight at most, or one in-memory SQLite row; never a row naming a file that is not
  there, which SQLite would create).
- An open connection whose row changes on disk in what its connect uses says so in a
  notification and keeps the settings it was opened with (tested). The tool's folds and
  selection are kept in `layout.json` (`databaseTree`, tested).

**Left.** No speed search, multi-select or drag. Once `schemas` is written, a schema new on the search path is only named until loaded by
hand. No Reconnect button in the notification of a changed row. No go to an object and no DDL of
an object (both in the probe's step 4).

### Step 5: the console

**Built** (2026-12-06; library `script`, `log`, `session`; app `workspace/console.rs`,
`query_output.rs`).

- **The library.** `script` splits a text into statements per dialect (strings, quoted names,
  comments nested where the dialect nests them, dollar quotes, a SQLite trigger's body,
  PostgreSQL's `BEGIN ATOMIC`), in char ranges, never panicking on half-typed text. The statement
  at the caret is the one holding it, else the one before while the caret is on its line after
  the `;` or on a blank line right under it, else the next (DataGrip's default outside a
  statement is nothing, and it asks whether to run the statement or the script). A selection is
  split alone. A statement's kind comes from its first words.
- **Manual transactions** (`transactions: manual`): a transaction opens before the first
  statement that needs one; commit and rollback are requests; on PostgreSQL every statement runs
  in a savepoint, so a failing one leaves the transaction open (DataGrip starts at the second).
  A user's own `BEGIN` in auto mode is followed. The transaction's state is asked of the
  database after every request, never counted: SQLite's autocommit flag; PostgreSQL's status
  byte of each ReadyForQuery, read off WEEP's own socket, the Query and Sync messages counted so
  the status is never read before an error's own ReadyForQuery; DuckDB's `txid_current()` asked
  twice (the crate's `is_autocommit` always says yes). Tested where the words mislead: a failed
  `PREPARE TRANSACTION` is a rollback, SQLite's `INSERT OR ROLLBACK` ends one, DuckDB's error
  aborts one. A session closing with a transaction of the user's open rolls it back and says so,
  and the store says the same where it drops a worker with one open.
- **The console.** A SQL file runs on a connection chosen in a status bar item (the toolchain
  item's form, a list in the Goto frame), kept per file in `layout.json` (`sqlConnections`),
  never in the workspace's shared files; with one connection it is the offer. `weep/database/run`
  (Ctrl+Enter, Cmd+Return, in a SQL file only; elsewhere the key stays Fleet's
  `editor/insert-new-line-below`) runs the statement at the caret or the selection's statements
  in order up to the first error; `run-file` the file's. A run icon sits on each statement's
  first line where the file has a connection. The running statement is marked in the editor; an
  error's place, where the database gives one, is a problem at that char until the next run or
  an edit at it. A statement's range, its error's place and the statements a run has still to
  send follow the edits made meanwhile (`console::follow`, tested). After a definition the
  catalog is read again.
- **Query Output** (bottom panel, WEEP's name): the log (each entry's time, statement, words and
  notices; a failed one in the error colour, a click on it going to its place) and result tabs
  holding the grid, the first tab not pinned taken by the next result. A double click on a table
  or a view in the Database tool shows its first page the same way, the name quoted per dialect.
  Commit, rollback and the mode's toggle are actions, the state shows in the status item and the
  tool's strip, and a disconnect, a closed window and a quit ask first with one open.
- **Results kept for their later pages** (`Session::run_kept`, `fetch`, `count`, one key per
  result tab). SQLite: the statement stays open on the worker's thread, a statement that writes
  is read whole, open ones are read to their end before a definition. DuckDB: its streamed
  result the same way, but DuckDB runs nothing beside an open result, so one is read to its end
  before any other statement, catalog read, commit or rollback, and the keep-alive waits.
  PostgreSQL: `DECLARE ... SCROLL CURSOR WITH HOLD`, read with `MOVE ABSOLUTE` and `FETCH`; in the
  user's transaction it outlives a commit but not a rollback; in auto mode the session begins a
  transaction of its own for it and commits it before anything but a page, a count or another
  kept result. A query a cursor will not hold and a write that gives rows are kept whole. What
  closes a result: the tab's next run, the tab closed, the connection's end, a rollback of its
  transaction; a page asked after says so. The row count only on a click (the paging label
  `1–500+`, or Last Page while no total is known; `console::page_step`, tested). Tested with the
  three real engines.

**Left.**
- A count or Last Page on a large SQLite or DuckDB result holds every row in memory
  (PostgreSQL's server keeps them).
- PostgreSQL's last page read alone computes a volatile column again, and a page between it and
  those read in order is read alone too.
- In auto mode on PostgreSQL an open result holds a transaction (and its locks) until the next
  statement or the idle disconnect.
- SQLite gave no error position in the runs seen. (`sqlite.rs` reads SQLite's byte offset where
  `rusqlite` reports an input error; no test covers it. DuckDB's errors never carry a place,
  `duck.rs`.)
- `SELECT INTO` is not seen as a write. (An `EXPLAIN ANALYZE` of a write typed by hand runs it,
  as any statement does; step 18's action rolls it back.)
- A notice arriving while idle waits for the next request.
- The log's text is not selected by the pointer (an entry is selected whole and copied);
  long lines are cut.
- The choice does not follow a renamed file, nor do the run icons (an editor's driver is set
  when it opens and when the connections or a choice change).
- A result as an editor tab beside the file (SQLTools' way) can be an action later, as the
  tiling already lets a tool be.

### Step 6: the grid, read-only, and CSV files

**Built** (2026-12-06; `grid`, `csv`; `data_grid.rs`, `workspace/tables.rs`).

- `grid` is the model: a cell's text (`NULL` apart from an empty string, numbers to the right,
  line ends and tabs shown, text cut at 200 chars, a blob as its first 16 bytes and its length),
  widths from the content (4 to 40 chars, 2 to 400 by a drag), a selection of cells, rows,
  columns or all with the keys' moves, copy (one cell as it is, several as TSV), export as RFC
  4180 CSV, a sort of the loaded page that says it is of the page only, pages of 500.
- `csv` reads CSV and TSV tolerantly in one pass (the delimiter among `,` `;` tab `|`, a guessed
  header, BOM, any line end, ragged rows) and parses a page from its own bytes, with no limit on
  size.
- `data_grid.rs` paints only the cells in view, the header and the row numbers frozen, both
  scrollbars, a column resized by a drag or fitted on a double click, a sort on a header's click,
  a detail area for a cell that is cut, the paging, Last Page and Export in a footer, cells on
  the grid in the tui skin. Every colour is an existing token.
- A `.csv`, `.tsv` or `.tab` file opens as text; a button in the Markdown layout button's place,
  or `weep/csv/toggle-table`, shows it as a table from the document's text (unsaved text
  included, read again when it changes). `weep/csv/toggle-header` overrides the header's guess.
- Export (`weep/grid/export-csv`) asks for a file name in the prompt under the toolbar and never
  writes over an existing file.

**Left.** No hover card. A drag selects without autoscroll. Export is of the loaded page or the
selection, never all pages. A file too big for an editor gets no table (`CsvFile` pages from disk
and is not used). The table's state is not kept in `layout.json`. The table button covers the
last header's end when scrolled fully right. Widths count chars, so wide glyphs are clipped. No
way to choose the delimiter. Text sorts char by char. A CSV file's table stays read-only. From
the probe's step 6, not built: a `WHERE` and `ORDER BY` field, a record view, the status bar's
position and aggregate items (copy as Markdown or `INSERT`s came with step 17).

### Step 7: the grid's editing

**Built** (2026-12-06; `edit`; `data_grid.rs`, `workspace/grid_edits.rs`).

- **What is editable** (`edit::target`): every column that is a table's comes from one base
  table (by the origin SQLite and PostgreSQL give; for DuckDB by WEEP's own reading of
  `json_serialize_sql`'s parse, run in an in-memory DuckDB of its own: one `SELECT` from one base
  table, plain column references and `*`, the `*` taken from the catalog and checked against the
  result's names), that table is a table in the catalog, and its primary key, else a unique key
  of columns that are not null, else SQLite's `rowid`, is among the columns. A loaded row whose
  key is NULL or comes twice makes the page read-only. A join, a `UNION`, a view, a grouped row,
  a `WITH`, a subquery and a statement that writes are read-only with the words why; a computed
  column of an editable result is the one read-only column.
- **Editing**: a cell in place (Enter, F2, a double click, or typing on it; Enter keeps, Tab
  keeps and moves, Escape drops), checked by its column's type where WEEP can (whole numbers,
  numbers, booleans, bytes as `\x` hex, SQLite's affinity), everything else going as text;
  `NULL` and the column's default as actions; rows added after the others and deleted (marked
  until the submit); a cell, the selection's rows, or all reverted. Marks in the diff colours,
  the row numbers in the git colours, `DEFAULT` dim where an added row's cell takes it.
- **Statements**: each row one statement by its key's loaded values (`UPDATE ... WHERE key =
  old`, `INSERT`, `DELETE`), names quoted, values as literals of the dialect, so the preview
  (`weep/grid/preview`) shows exactly what runs. An `UPDATE` and an `INSERT` return the row
  (`RETURNING`), shown as the database holds it; a statement that changed no row or more than
  one fails the submit.
- **Submit** (decision 8): one request on the connection's worker (`Worker::apply`), its
  statements and words in the log. Auto: one transaction, committed; any failure rolls all back
  and the changes stay pending with the database's words. Manual: inside the open transaction
  (opened if none); a failure takes back the submit's own statements through a savepoint
  (SQLite, PostgreSQL), while DuckDB, which has none, says how many stay in the transaction.
  A connection that is not open is connected first.
- The result tab counts its pending changes, is kept like a pinned one, and asks before its
  cross, another page, the window's close or a quit drop them; a disconnect does not ask, the
  changes staying pending. Tested with the three real engines (`tests/edit.rs`, PostgreSQL on a
  scratch cluster).

**Left.** The values go as literals, not bound parameters (the drivers' run takes none; literals
are what the preview shows; DataGrip sends prepared statements). A value over several lines, or
with a tab, is not edited in place. No text editor for a long value, no date picker, no paste of
several cells. DuckDB's `*` with `EXCLUDE` or `REPLACE`, a qualified `*` of an alias, a view, a
`WITH` and a subquery stay read-only. A join is read-only even where each side's key is there
(DataGrip edits it since 2025.2). After a submit a computed column of the row keeps its old value
until the statement is run again. An added row sorts with the others on a later sort. Undo is the
revert; there is no undo stack. A page asked for while changes are pending drops them after the
question; they are not kept across pages. A DuckDB failure inside an open manual transaction
keeps the statements before it (said, not taken back). Escape in the cell editor drops the edit
without a question.

### Step 8: completion and the first inspections

**Built** (2026-12-06; `complete`, `inspect`; `workspace/sql_complete.rs`).

- **Completion** stands on `script`'s lexer and splitter, not on the grammar, and is tolerant of
  half-typed text (a test completes at every char of a broken script in all three dialects).
  What the caret is in: a statement's start, a table's place (after `FROM`, `JOIN`, `INTO`,
  `UPDATE`, `TABLE`, `REFERENCES`, a `FROM` list's comma, `CREATE INDEX ... ON`), an
  expression's (the select list, `WHERE`, `ON`, `SET`, `ORDER BY`, `GROUP BY`, `HAVING`,
  `RETURNING`, a function's brackets), an insert's column list, after `q.` or `s.t.`, after a
  table or an expression; nothing in a string, a comment, a number or a new name.
- **The scope**: `FROM`, `JOIN`, `UPDATE`, `INTO`, `DELETE ... USING` with aliases, CTEs with
  their columns, subqueries in `FROM` with theirs, table functions by name; the caret's query
  level first, an outer one after, set operators splitting a level.
- **Items** from the catalog only: the CTEs, the current schemas' tables and views, the other
  schemas' names, then their tables qualified; columns with their type at the right; the
  aliases; the current schemas' routines; the dialect's keywords and common functions; after
  `JOIN`, a table a foreign key ties to one in scope with its `ON` condition, after `ON` the
  condition itself. PostgreSQL's names fold to lower case unquoted; names are quoted only where
  they need it; keywords follow the case typed. The order is the Goto matcher's score.
- **In the app**: Fleet's completion popup with `.` as its trigger, Ctrl+Space included; the
  auto popup only after a name's char or a dot. The catalog is the store's for the file's
  connection (the cache's before a connect); with none, keywords only; nothing connects.
- **Inspections** (`inspect`), as problems under their own source, 500 ms after an edit rests
  and whenever a catalog changes: an unknown table (every schema it could be in read; not a
  system name, a CTE, or made, renamed or attached in the script); an unknown column of `t.c`
  where all of `t`'s columns are known; an ambiguous unqualified column (two or more known tables
  of its level have it, no `USING` or `NATURAL`, no output alias of that name); an `UPDATE` or
  `DELETE` without `WHERE` as a weak warning, also with no connection. Only queries and changes
  are inspected.

**Left.** No column completion with nothing in scope (DataGrip offers every table's and adds the
`FROM`). `*` over a table function leaves a CTE's columns unknown. A lateral column alias is not
offered. No completion of types, of `INSERT`'s `VALUES` by the column list, of a routine's
arguments, of the dialect's `PRAGMA` names or settings. The keyword lists and the common
functions are WEEP's own picks, not a dialect's full set. DuckDB's unqualified lookup is taken as
wider than it is (every loaded schema), so an unknown table there can go unsaid. An unknown
unqualified column is not inspected. The other 40 or so of the 44 inspections a syntax tree and
the schema can carry are not built (of DataGrip's 68: 30 need only a tree, 14 the tree and the
schema, 13 a type system, 6 are MongoDB's, 5 could come from an open lint tool), nor quick fixes
for these.

### Step 9: Open DDL and Reveal (the revisit, 2026-12-20)

**Built** (2026-12-20; library `ddl`, `reveal`, `Session::ddl` and `Worker::ddl`; app
`database_tool.rs`, `database_store.rs`, `workspace/databases.rs`, the editor menu in
`workspace/workbench.rs`).

- **Open DDL** (`weep/database/open-ddl`, "Show SQL Definition" in the tool's menu on a table,
  view, index, trigger, routine or sequence row) reads the object's definition through the
  connection's `Worker`, in order with its statements, only on the action. A closed connection is
  opened first, as for a statement: the user asked for something of the database. SQLite gives
  `sqlite_master`'s `sql`; DuckDB the `sql` column of `duckdb_tables()`, `duckdb_views()`,
  `duckdb_indexes()` and `duckdb_sequences()`, and a macro is put together from
  `duckdb_functions()`; PostgreSQL prints views, routines, indexes, triggers and constraints
  (`pg_get_viewdef`, `pg_get_functiondef`, `pg_get_indexdef`, `pg_get_triggerdef`,
  `pg_get_constraintdef`), and a table and a sequence are put together from `pg_catalog`: the
  columns with type, collation, default, identity, generation and `NOT NULL`, then the
  constraints; a partitioned table's `PARTITION BY`, a partition as `PARTITION OF` its parent,
  a foreign table's server; a sequence's options and its `OWNED BY`. A table's or view's
  statement is followed by its indexes and triggers, and on PostgreSQL its comments. Inside a
  PostgreSQL transaction the read runs under a savepoint, so a failure leaves the transaction
  as it was. Each engine's test runs every definition again in a fresh database (PostgreSQL:
  the schema dropped and made again) and finds the same catalog.
- **Where it shows**: a read-only editor tab of a `.sql` file written beside the connection's
  catalog cache (`db-cache/.../<key>.ddl/<schema>.<name>.sql`, `docs/weep-ids.md`), replaced at
  each Open DDL and attached to the connection, so it has the SQL colours, completion,
  inspections and Reveal, and a selection of it can be copied into a console. Read-only, since
  editing it would change nothing in the database, and it is no console of the workspace's
  (decision 3): an edit brings up the read-only card. An error (an aggregate PostgreSQL
  prints no definition of, an index SQLite made for a constraint, an object gone since the
  catalog was read) is a notification with the database's or WEEP's words.
- **Reveal** (`weep/database/reveal`, "Select in Database Tool" at the top of a SQL file's
  editor menu while the file has a connection) reads the name at the caret through
  `complete`'s scope (`reveal::named_at`, tested): a table's name in `FROM`, `JOIN`, `INTO`,
  `UPDATE` as the scope resolved it, its schema when the caret is on the qualifier, an alias
  as its table, `alias.column`, `table.column`, `schema.table.column`, an unqualified column of
  a table in scope (the caret's own query level first), a routine by its call, a schema. A CTE
  or a subquery is said to be the statement's own. It reads the store's catalog alone (the last
  read or the cache's) and never connects; the tool opens, the rows above the object unfold and
  it is selected and scrolled to. A name the catalog does not know, a caret on no name, or no
  catalog yet is said in a notification.
- Both skins: the rows are the tool's and the editor's existing menus, the file an editor tab;
  no new size or colour.

**Left.** Reveal of an index, a trigger, a key or a sequence from a name (`complete`'s scope
names no such thing). A DDL file is not refreshed when the catalog is; Open DDL again replaces
it. PostgreSQL: a table that inherits from another prints all its columns and no `INHERITS`; a
partition's own constraints beyond its parent's, storage parameters, tablespaces, owners,
grants, row security and an aggregate's definition are left out; a type, domain or extension
has no row to ask from. DuckDB: a macro's parameter defaults are not kept by
`duckdb_functions()` and are lost; macro overloads are told apart by their parameter names
only. The tab's run icons stay (running a definition again fails as the object exists).

Seen on screen 2026-12-20 (`xprobe.py`, a debug build, a SQLite fixture, both skins): the
editor menu's top row on `q.sql`, `orders` selected in the tool from the caret on `FROM orders
o` with every row above it unfolded, `main.orders.sql` opened with the table, its index and
its trigger, and the read-only card on a typed key; with the caret on `SELECT` the notification
says there is no name at the caret.

### Step 11: query history

**Built** (2026-12-20; library `history`; app `history_popup.rs`, `workspace/query_history.rs`).

- **What is kept.** Every statement a SQL file runs (the caret's, a selection's, a file's, a run
  icon's) and every one run again from the history, when its answer comes: the text whole, when
  it was sent (its end less its time), how long it took, rows fetched (and whether there were
  more) or changed, done, cancelled, or failed with the error's code alone (the database's words
  may quote the data), the SQL file by its path in the workspace, and the connection's name.
  Not kept: a table's rows asked for in the Database tool, a statement never sent (its
  connection closed first: the store's own error after no time), one over 100,000 chars, and
  one a password, a key or a token could be in.
- **Never a secret** (`history::secret`, tested per dialect). In every dialect: `password`,
  `passwd`, `passphrase` or `pwd=` anywhere in the text (a name, a string, a comment: a column
  called `password` keeps its statements out too, a `WHERE password = '...'` holding one), and
  a URL with a password (`scheme://user:secret@host`). PostgreSQL: the roles' `PASSWORD`, user
  mappings', subscriptions' and `dblink`'s connection strings are the words' cases; besides,
  pgcrypto's calls taking a key (`crypt`, `pgp_sym_*`, `pgp_pub_decrypt*`, `encrypt`, `decrypt`,
  `hmac`). SQLite: SQLCipher's and SEE's `PRAGMA key`, `rekey`, `hexkey`, `hexrekey`, `textkey`,
  `textrekey`, `activate_extensions`, `ATTACH ... KEY`, a URI's `key=`. DuckDB: `CREATE SECRET`,
  a setting with `SECRET`, `TOKEN`, `KEY`, `CREDENTIAL` or `CONNECTION_STRING` in its name
  (`SET s3_secret_access_key`, `motherduck_token`), `ENCRYPTION_KEY`, `add_parquet_key`, a
  string holding `token` or `secret` (`ATTACH 'md:?motherduck_token=...'`). MySQL and MariaDB
  (`history::mysql`, read by MySQL's lexer): `IDENTIFIED BY`, `IDENTIFIED WITH ... BY`
  or `AS`, `AES_ENCRYPT` and its kin; `SET PASSWORD`, `MASTER_PASSWORD`, `SOURCE_PASSWORD` being
  the words'. `secret`'s match on the driver has no catch-all, so a driver added to
  `Driver` must name its forms there, and `Driver::Other` is read with every dialect's.
- **Where** (`history::path`): `db-history/` in WEEP's config folder, a file per workspace and
  connection named as `db-cache/`'s, never in the workspace. JSON lines: a header naming the
  root and the key (a file another's flattens to is not read), then a run a line, appended; a
  line that does not parse (a crash mid-write) is passed over. The newest 1,000 runs of the
  last 90 days: once a file is 10 % over the count, or its oldest run past the age, it is
  written again whole, cut back. One file is written at a time in a process.
  `weep.database.queryHistory` (on by default) off keeps nothing more.
- **For an agent** (step 14): `history::recent(config, root, key, &Query)` gives a connection's
  runs newest first, filtered by words (each word of the text in the statement, case aside),
  at most a limit, each statement once if asked (`distinct`), with no gpui.
- **`weep/database/history`** (Goto's Actions, under `weep/database/`'s visibility rule): the
  active SQL file's connection's runs in the Goto frame under the toolbar, as the Keymap and
  Theme selectors are: "Query History: <connection>", a search field filtering by words, a row
  per run, newest first, the statement's first line at the left and at the right when it ran
  (`14:02` today, the date before), how long, and what it gave (`3 rows`, `first 500 rows`,
  `2 changed`, `done`, `failed 42P01`, `cancelled`; a failure in the error colour); under the
  rows the selected statement's first six lines. Enter (or a click) puts the statement into the
  file at the caret, ended with `;`; Ctrl+Enter (Cmd+Return) runs it again on the connection as
  a run of its own (a result tab, the log; no marks in the file, which does not hold it);
  Escape or a click outside closes. The tui skin has the same box as the selectors, the times
  in the row's right column, the keys in the bottom edge, no preview. With no SQL file, or no
  connection for it, a notification says so.
- **Why a popup, not a Query Output tab**: the history is asked for from a SQL file and answered
  with a key, as Goto's lists are; a popup keeps no state, takes no room from the result tabs,
  and is not the modal dialog DataGrip's history window is (no dialog tree, rule 5 of
  admission). It closes on Escape and leaves the focus in the file it came from.

**Left.**
- Each run is a row: a statement run five times shows five times (DataGrip's list merges them;
  `Query::distinct` can, the list does not ask for it yet).
- No way in the app to clear a connection's history or drop one run (`history::forget` exists;
  the file can be deleted); a connection removed from its file keeps its history.
- The setting is on no Settings page (the pack has none yet), and the limits are not settings.
- Two WEEP processes writing one connection's file at once may lose a line at a rewrite.
- A statement a file ran is kept with its text as sent: one with `password` in a column's name
  is left out, and one with a secret in a form not listed above is kept.
- Run again, the statement is not marked in the file it came from, and its record has no file.
- Seen on screen (2026-12-20, `xprobe.py` display 190, a debug build, SQLite): a file run
  keeps its four statements and leaves `PRAGMA key` out; the list over two sessions, its filter,
  Ctrl+Enter and Enter, and the tui skin's box. Not seen: PostgreSQL and DuckDB on screen, a
  history past its limits, the zoomed or narrow window. SQLite's error code shows as rusqlite
  names it (`failed Unknown` for most errors). Enter at a line's start leaves the statement
  and the line's old text on one line.

### SQL as a language (for the console)

**Built** (2026-12-06). A row in `weep-lang` (`sql`: `.sql` and `.ddl`, `--` and `/* */`, no
server or tool; `csv` and `tsv` rows with no grammar, so those files are known by language and
still open as plain text) and the eighth grammar in `weep-syntax`, `tree-sitter-sequel` 0.3.13
(MIT; 45 MB of C, slow to build the first time; its parse tables written compact at build time,
below): colours through the keys the other grammars
use, folds (a block comment, a statement over several rows, a bracketed list, a dollar-quoted
body), brackets, expand and shrink, `complete-statement`, and the outline of what a script
creates. The grammar is one dialect: of 45 valid statements pinned in a test, 23 parse with an
error (none of the 11 common ones, 4 of 12 of PostgreSQL's, all 9 of SQLite's, 10 of 13 of
DuckDB's). Hence decision 7; the outline parses each statement again alone where the top level
has an error, or takes the name from the words after `CREATE`.

**Size** (2026-12-13). Compiled as published, the grammar was some 13 MB of the binary, and
v0.7.0 left it out (a feature, off: a `.sql` file was plain text). 10.2 MB of it was the 6,237
"large" states of its parse table, a `uint16_t` for each of 820 symbols, mostly zeros.
`crates/tree-sitter-sequel` (patched in for the published crate, its `parser.c` the published
file's bytes gzipped) writes all but the first two in the compact form tree-sitter's runtime
reads for every other state (`bindings/rust/compact.rs`), so the grammar is 4.4 MB: the same
trees (1,058 parses of 77 SQL files, whole, cut short and edited, alike with the published
grammar's) at some 17% more parse time. Back in every build.

**Left.** Colours inside the statements
the grammar does not know are only partly right. No SQL inside dollar quotes or other languages'
strings. An index without a name has no outline row. In 1 of 1,750 rounds a broken SQL text
parsed again from its old tree differed from a fresh parse (accepted in the test only when both
have errors).

### Step 14: the MCP server for agents

**Built** (2026-12-20; `crates/weep-mcp`, `workspace/mcp.rs`; decision 13). Taken from the
DataGrip extension's behaviour (its manifest's four permission settings, its skills' tool list,
the MCP entry it writes for Claude Code), never its words: the tools' names and descriptions
are WEEP's own.

- **Transport.** MCP's Streamable HTTP, written by hand on `std::net` (`http`, `rpc`, `server`):
  POST of JSON-RPC answered with `application/json`, a notification with 202, GET and DELETE
  with 405 (the server sends nothing unasked and keeps no session). It listens on 127.0.0.1
  alone, at a port the system picks, with a 256-bit bearer token made at its start from the
  system's generator; every request is checked for the token (compared in constant time), a
  `Host` naming loopback and, where a browser sends one, a loopback `Origin`, so no web page can
  reach it or rebind a name to it. Protocol versions 2024-11-05 to 2025-11-25.
- **The dependency choice.** The official `rmcp` crate (Apache-2.0, 3.16) serves Streamable
  HTTP only as a `tower` service, so it needs `hyper` and `hyper-util` (or `axum`) besides
  `http`, `http-body`, `sse-stream`, `tokio-stream`, `schemars`, `rmcp-macros` and more; none of
  `hyper`, `axum` or `tower` is in WEEP's tree. The server needs one request at a time per
  connection from a client on the same machine, so it is some 250 lines of HTTP/1.1 and
  JSON-RPC on `serde_json`, and its one dependency besides `weep-db` and serde, `getrandom`
  0.3 for the token, was in the tree already (through `tempfile`): no crate added, no GPL.
- **One server a WEEP process, a path a workspace.** `weep.database.mcp.enabled` (off by
  default) starts it and its turning off stops it. Each workspace registers with it and gets a
  random key; every terminal the workspace opens while it runs has `WEEP_MCP_URL`
  (`http://127.0.0.1:<port>/mcp/<key>`) and `WEEP_MCP_TOKEN`. An agent started there reaches
  that workspace's connections (its own file's and WEEP's config folder's, the latter as
  `user:<key>`) and no other's; the agent picks nothing. `/mcp` alone answers while one
  workspace is open. A closed workspace's path answers 404.
- **The client's configuration.** `weep/database/mcp/write-config` writes the workspace's
  `.mcp.json` (every other entry kept) with `weep-database`: `"url": "${WEEP_MCP_URL}"` and
  `"Authorization": "Bearer ${WEEP_MCP_TOKEN}"`, which Claude Code expands from the
  environment when it starts. Neither the port nor the token is in a file, and the file can be
  committed. Chosen over a copied `claude mcp add` line: the file is the project's, read by an
  agent started in the workspace without a step of the user's, and a pasted line would put the
  token in `~/.claude.json` unless written with the variables. (`claude mcp add --transport http
  weep-database '${WEEP_MCP_URL}' --header 'Authorization: Bearer ${WEEP_MCP_TOKEN}'` does the
  same by hand.)
- **The tools** (`tools`): `list_connections` (id, name, driver, where it goes without a
  password, read-only, state, server), `test_connection`, `create_connection` and
  `edit_connection` (a row of `.weep/connections.json`, the user name in the `.local` twin; a
  password in the arguments, the URL or the properties is refused), `list_schemas`,
  `list_objects`, `describe_object` (columns, keys, foreign keys, indexes, checks, triggers, the
  DDL where the catalog keeps it), `preview_table`, `run_sql` (several statements in order,
  stopped at the first error), `fetch_rows` (any offset of a kept result), `cancel`,
  `export_result` (every row as CSV to a new file inside the workspace). Rows come as CSV with
  NULL an empty field and an empty text `""`, a page of 100 (at most 1,000); the last 32
  results are kept, their keys above the console's. The recent queries (`query_history`) and a
  file's import (`import_file`) came with step 17; export's `Format` takes the files step's
  formats.
- **Permissions** (`permission`): `weep.database.mcp.permissions.readSchema`, `writeSchema`,
  `readData`, `writeData`, each `ask` (the default), `allow` or `deny`, read from the user's
  settings alone (a workspace's file cannot loosen them; the Settings page's "Database Tools for
  Agents" group, Tools section, user scope only). Listing connections and `cancel` need none,
  a test and the schema tools read schema, a preview reads data. A SQL text is split by the
  connection's dialect and each statement classified by `script`'s lexer (past comments,
  strings and quoted names): `SELECT`, `TABLE`, `VALUES`, `SHOW`, `EXPLAIN`, `DESCRIBE`, a
  reading `WITH` or `PRAGMA` read data; `INSERT`, `UPDATE`, `DELETE`, `MERGE`, `COPY`, `CALL`,
  `REPLACE`, a writing `WITH` and the transaction statements (a `COMMIT` keeps writes, on the
  user's session) change data; `CREATE`, `ALTER`, `DROP`, `TRUNCATE`, `GRANT`, `REVOKE`,
  `COMMENT`, `RENAME`, `SELECT ... INTO`, a setting `PRAGMA` and everything else (`SET`,
  `ATTACH`, `VACUUM`, `DO`, ...) change the schema, the most dangerous kind; `EXPLAIN ANALYZE`
  is the statement it runs. A text needs each category of its statements: one denied denies
  the call unrun, and one prompt asks for all that are asked. A denial answers the agent with
  the setting's key or "the user said no"; no answer in 120 s denies.
- **The prompt.** A card over the window's bottom right (the tui skin: a box under the
  toolbar's right) with "An agent asks: ...", the tool, the connection's name and the
  categories, the exact SQL in the editor's font (scrolling past 12 lines; cut with `…` in the
  tui skin), and Deny and Allow. Not modal: the window goes on, several cards stack, and the
  call waits on its own thread. A connection the agent creates or edits is said in a
  notification.
- **Quiet.** Off until the user turns it on; nothing listens, no thread runs and the terminals'
  environment is unchanged before. A tool may open a connection (and the store then asks for a
  password in its own dialog): the agent asked for it and the user allowed the call, or the
  user's setting allows it, which counts as "asked" under decision 4. A password never passes
  through the server, in either direction.
- **Tests.** `weep-mcp`'s 22 unit tests (the classification table, the unknown as a schema
  change, words in strings and comments, `EXPLAIN ANALYZE`, a text split per dialect, the modes
  and decisions, HTTP's reading, the loopback checks, the token, the `.mcp.json` merge, the
  tools' schemas, CSV, export paths) and `tests/handshake.rs`'s 5 over real HTTP on a SQLite
  file through `weep_db::Worker`: `initialize`, `notifications/initialized`, `tools/list`,
  `ping`, an unknown method; the door without the token, with a web page's `Origin`, at another
  path and after the workspace is gone; schemas, objects, a description with its DDL, a preview,
  pages, a whole export and its refusals, several statements stopped at an error; one prompt for
  a text with the whole SQL, a no, no answer, a setting's deny unasked; connections created and
  edited, a password refused. In the app, `workspace/mcp.rs`'s and `settings_schema.rs`' tests
  (the prompt's words, the tui box's cut, the ids, the rows in the user scope alone).

Tried with Claude Code (2026-12-20, a scratch `HOME`, the server serving a SQLite workspace
from a harness over `weep_db::Worker`, not the app): an entry added with `claude mcp add
--transport http` and the two variables in single quotes was kept with `${...}` (the token not
in `~/.claude.json`) and `claude mcp list` connected through it; the `.mcp.json` entry this
action writes is listed, pending the user's approval in `claude` as every project server is.

**Left.** No real agent was run in the app's terminal (step 17 drove it with a scripted client
of its own over the same transport; the `claude` CLI was not started, as it would start an
agent on the owner's account). An agent's statements are not in the Query Output log nor in
the query history. They run on the connection's
one session: in manual transaction mode they join the user's open transaction, and a
`BEGIN` or `COMMIT` of the agent's is the user's too (asked as changing data). A `SELECT` that
calls a function with side effects is read data. Terminals opened before the server started
have no variables. Answers are JSON text alone (no `structuredContent`, no output schemas); no
progress notifications or cancellation from the client (`cancel` stops the running statement
instead). A symbolic link inside the workspace can lead an export out of it. "Allow for this
session" is not offered. The prompt takes no keyboard focus (Tab does not reach its buttons).

### Step 12: the connection form, and connections in and out

**Built** (2026-12-20; library `form`, `transfer`, `datagrip`; app `connection_form.rs`,
`workspace/connection_forms.rs`, `database_tool.rs`).

- **The form is an editor tab** (decision 12), one per connection, in both skins: the name;
  the driver as a row of chips, one per row of `form::DRIVERS` (SQLite, DuckDB, PostgreSQL; a
  new driver is one row there, and a test fails until every driver WEEP has is a row); "Fields"
  or "URL", each following the other where it parses (a URL's parameters are kept while the
  fields agree with it); a file database's file with a browse button (the platform's file
  picker; a file inside the workspace written relative to it) or "In memory"; a server's host,
  port (the row's port as the placeholder), database, user, authentication (password, none,
  `~/.pgpass` where the row has it), the password (masked) and how it is kept (the keyring,
  until WEEP quits, ask each time); transactions, read-only, the idle disconnect in seconds;
  and where the connection is kept (this workspace, or every workspace through WEEP's config
  folder).
- **Save** writes the shared file and its `.local` twin through `Connections::save` (only what
  differs from the default; every key the form does not show kept as the file had it, tested);
  a connection moved to the other folder keeps its id and the user's part. The typed password
  goes to the keyring under `weep://connection/<id>` for its account, to WEEP's memory, or
  nowhere, by the chosen `savePassword`, once the row is in its file; never to a file. A
  password typed into the URL is cut out of it into the password field, and said.
  **Test Connection** opens the form's values on the side, saved or not (the typed password,
  else the one kept for the connection), and says under the buttons what answered and how fast,
  or the database's error. **Delete** asks first, then closes the connection, takes the row and
  the user's part out of the file and closes its form; the store forgets its password when it
  reads the files again. Enter in a field saves.
- **A hand edit shows**: when the store reads the files again, each value the user left as it
  was loaded takes the file's (`Draft::rebase`, tested); a connection gone from its file says
  so, and Save adds it again.
- **The entry points**: a `+` in the tool's header (`[ + ]` in the tui skin); Edit Connection,
  Rename…, Copy Connection, Paste Connections and Delete… on a connection's menu; and in the
  empty tool, as the extension's welcome view, a quick add per driver (the form with it chosen)
  and Import from DataGrip…, beside Open Connections File. Rename asks for the name in the
  confirm dialog with a field; a connection known by its name keeps the user's part and an open
  form under its new name.
- **Copy and paste.** Copy (`secondary-c` in the tool) puts WEEP's JSON row on the clipboard,
  without its id and without a password: it is the file's own format, so it keeps every key a
  row can have (DataGrip's XML has no place for most of them), it pastes into a connections file
  by hand as it is, and it never holds a password, as the file never does. Paste
  (`secondary-v`) takes that row, a list of rows, a whole connections file, or DataGrip's data
  source XML (its clipboard's form too, `#` lines first), into the selected connection's file
  (the workspace's where none is selected), and says in a notification what was added, what
  was left out and why (a driver WEEP lacks, no file, host or URL), and that a password found
  was not taken.
- **Import from DataGrip** reads the workspace's own `.idea/dataSources.xml` with
  `dataSources.local.xml`, or asks for a project folder where it has none. By driver id
  (`sqlite.xerial` is SQLite's: the part before the first dot when the whole id is not a
  driver's); the URL becomes the fields where they say all of it, else stays as `url`;
  `$PROJECT_DIR$` and `$USER_HOME$` resolved; read-only, `auto-commit` false as manual
  transactions, the user's name and `no-auth` or `pgpass` from the per-user file. The data
  source's uuid is the connection's id, so a second import adds nothing. No password is read
  from anywhere; one found in a URL is cut out and counted. Tested on WEEP's own fixtures in
  DataGrip's shape (no real `dataSources.xml` was on the machine).
- Seen on screen 2026-12-20 (`xprobe.py`, a debug build, both skins): the empty tool's quick
  adds open the form with their driver; a SQLite connection saved by Enter in the file field
  (the file written as `data/shop.sqlite`, no per-user file) and tested ("Connected: SQLite");
  a hand edit of the name and a new `color` key reached the open form and its tab; the import
  added two data sources and said a password was not taken; Ctrl+C then Ctrl+V in the tool
  added "reports@pg 2"; the connection's menu; Delete's question and its tab closed; in the tui
  skin the form on cells, its chips pressed by Tab and Space.

**Left.** No speed search or drag of connections in the tree, and no cut. The schema choice of
DataGrip's `dataSources.local.xml` (`introspection-scope`) is not imported, nor an SSH
configuration of DataGrip's own folder, nor a global data source of it (its SSL and SSH settings
of a project are, since step 16). The form has no control for `properties`, `isolation`,
`switchSchema`, `timeZone`, `keepAliveSeconds`, `startupScript`, `folder`, `color` or `comment`
(kept as the file has them). A URL's parameters other than the encryption's (step 16) are lost
when the fields are edited away from it. A typed password is kept on Save without the
server having taken it (the password prompt keeps one only after a connect). Delete asks rather
than offering an undo. The import's folder picker and the browse button are the platform's
dialogs and were not driven in a test.

### Step 13: data files as tables, a file's import, export in more formats

**Built** (2026-12-20; `datafile`, `import`, `export`, the CSV reader's quote; `import_form.rs`,
`workspace/tables.rs`; the reference is the DataGrip extension's Data File Viewer and its
import and export skills, behaviour only).

- **Files as tables** (`datafile`): a `.parquet` file and a spreadsheet (`.xlsx`, `.xlsm`,
  `.xlsb`, `.xls`, `.ods`) open in an editor tab as a table only, the same grid as a CSV
  file's: pages of 500, sort of the page, copy, export. Their document is never read as text
  (it is made as a file too big to read is), so nothing is read before the tab opens, and the
  table is read off the main thread. A Parquet page reads only the row groups it lies in
  (`parquet`'s row API, no Arrow, the Snappy, Zstandard, gzip and LZ4 codecs); Parquet's types
  show as portable names (`BIGINT`, `DOUBLE`, `DECIMAL(p,s)`, `DATE`, `TIMESTAMP`, `TEXT`,
  `LIST`...), its values as the grid's (dates and timestamps as ISO text, nested values as
  their text). A spreadsheet (calamine) shows one sheet at a time, its sheets a row of
  choices above the grid; the sheet is read whole at the open (one compressed XML part that
  has to be read through to reach any row), its header guessed as a CSV file's is and
  overridden by `weep/csv/toggle-header`, a column with no header named by its letters, a
  column's type from its cells, a date cell as `YYYY-MM-DD`. A CSV file past
  `localBigFileMinimumThreshold`, which had no table, is now read from the disk a page at a
  time as these are (step 6's `CsvFile`). The quiet rule holds: the tools' visibility counts
  these files as it counts a CSV file.
- **Import** (`import`, `import_form.rs`): from the Files tree's menu on a CSV, TSV, Parquet or
  spreadsheet file ("Import into Database Table...", `weep/csv/import`, also from the file's
  own tab), or from a table's or a schema's menu in the Database tool ("Import Data from
  File...", `weep/database/import-data`, which asks for the file in the prompt under the
  toolbar, completed as `open`'s path). The file's tab shows its table with the form at its
  right: no dialog. The form holds the source's reading (a CSV file's delimiter, quote and
  header, a sheet's header; the table beside it shows the file read so, and the sheet is the
  one shown), the target (connection, schema, an existing table or a new one named after the
  file), the columns (each source column with its inferred type mapped to a target column or
  skipped; for a new table its name and its type in the connection's dialect, both
  changeable), every problem at once before anything is written (nothing mapped, an unknown
  or generated target, a target claimed twice, a NOT NULL column without default left out, a
  new table's empty or repeated names, a name an existing table has), and Import with its
  progress and Cancel. Columns map by name: the same, then any case, then the same letters
  and digits. Types are inferred per column from what the file names (Parquet, a sheet's
  cells) or from a CSV file's first 10,000 rows, and given per dialect with the driver as the
  parameter (SQLite, PostgreSQL, DuckDB, MySQL and MariaDB; any other gets the standard's
  names). The rows go in batches of 500 as multi-row `INSERT`s with
  the dialect's literals, in one transaction with the `CREATE TABLE` first; a value that does
  not fit its column is found before it is sent, a refused batch is run again row by row in a
  second transaction to name the row (the same on DuckDB, which has no savepoint), and any
  failure or a cancel rolls everything back and says "Row N: the database's words. Nothing
  was imported". The import runs on the connection's worker (`Worker::import`, progress at
  most ten times a second), refuses to start inside a transaction the user has open, and
  commits its own whatever the connection's mode. The catalog is read again after it.
- **Export** (`export`): the grid's footer button is now a menu of five formats
  (`weep/grid/export`), each its own action: CSV (as before), TSV (what a spreadsheet pastes
  and `cut` splits), JSON (an array of objects by column name, numbers as numbers, NULL as
  `null`, a repeated name made unique: what scripts read), Markdown (a GFM table for an issue
  or a document), SQL `INSERT` statements (one a row, the columns named, the values in the
  connection's dialect, into the result's own table when every column comes from one, a file
  table's name after the file, else `result`). Each is a few lines over what the grid had,
  with no crate added; XLSX and Parquet writing were left out (a writer crate each in the
  binary, and those files read back as tables already), HTML and XML too (nothing reads them
  that does not read one of the five). The prompt offers the name with the format's
  extension. A file's table exports every row of the file (written off the main thread, a
  row at a time), the selection only when cells are selected; a result exports its loaded
  page or selection, as before.
- **Size**: the Linux release binary went from 103,788,840 to 107,338,504 bytes (+3.4 MiB, the
  two crates with their codecs and the step's own code; measured 2026-12-20 with
  `cargo build --release -p weep`, unstripped as before). That is small beside DuckDB's 49 MB,
  so neither `parquet` (Apache-2.0) nor `calamine` (MIT) is behind a feature; neither brings a
  GPL crate.
- **Seen** (`xprobe.py` headless, display 210, both skins): a Parquet file of 2,500 rows in
  three row groups as a table with its types; the export menu, a JSON export of the whole file
  (2,500 rows) from page 1; a spreadsheet's two sheets switched; the Files tree's row on a CSV
  file, the form beside its table, Connect from the form, the schema chosen when the catalog
  came, an existing table chosen and its columns mapped by name, 3 rows imported into SQLite,
  the same import again refused with "Row 1: UNIQUE constraint failed: people.id. Nothing was
  imported" and nothing written; the form and the sheets in the tui skin.
- Tested: `weep-db`'s unit tests (the type inference, the mapping and its check, the
  statements, the conversions, the five formats, the quote) and `tests/files.rs` against real
  files and engines: a Parquet file of three row groups paged across them, a spreadsheet of
  two sheets zipped by hand, a CSV file imported into SQLite (and DuckDB with the feature) with
  a refused row named, a value that does not fit, a cancel and a transaction left open, a
  Parquet file through a worker into a SQLite file, a sheet exported as `INSERT`s and read
  back.

**Left.** A spreadsheet is read whole (memory: the sheet's cells), and a sheet's formulas show their last
computed values; merged cells, hidden rows and several tables on one sheet are not told apart.
A Parquet or spreadsheet file changed on disk is read again only when its tab opens again. No
`nullText`, trim, charset or first-column-is-header option; no import of a JSON file or of a
query's result (the extension has both); no "insert inconvertible as NULL", no disabling of
constraints, no partial import (any failure rolls all back, as the owner's step asked; the
extension keeps the rows that went in). A table's columns are mapped once the catalog is read;
a table made outside WEEP needs a Refresh first. Export of a result is of its loaded page
(every row only for a file's table); no export options (header, transpose, a `CREATE TABLE`
before the `INSERT`s). A decimal column of
a CSV file is inferred as a float type. Not seen in the app: the Database tool's "Import Data
from File..." and its prompt, a new table made from the form, Cancel during a long import, a
CSV file too big for an editor as a table, PostgreSQL and DuckDB from the form (both tested in
`weep-db`, DuckDB with its feature), the light theme.

### Across the steps

**Left.**
- The visibility rule's edges, as built ("What makes the tools show"): `.ddl` files and the
  per-user connections file alone do not make the tools show, nor a database git ignores deeper
  than three folders down or past the walk's 2,000 entries.
- Everything under "The closing pass", "Left".
- The probe's points on the console are taken: history in step 11, parameters and the query
  plan in step 18.

### Step 10: the run outside a statement, and column-name hints

**Built** (2026-12-20; library `script::outside_statements`, `hints`; app
`workspace/console.rs`, `workspace/sql_complete.rs`; settings `weep-settings/src/sql.rs`).

- **The run outside a statement** (`weep.database.runFileOutsideStatement`, off by default as the
  extension's `datagrip.editor.runWholeDocument`). Read where `weep/database/run` decides what it
  sends (`console::pieces`, `RunScope`). On, with no selection and the caret in no statement,
  the run sends every statement up to the first error, as `run-file` does. "In no statement" is
  `script::outside_statements`: neither of `at_caret`'s first two rules holds (in a statement's
  text, on its last line, or on the blank line right under it) and the caret's line is blank. So
  a caret in a statement's leading comment, or in the indent before it on its line, still runs
  that statement, and a blank line right under a `;` still runs the statement above, as before;
  the second blank line between two statements, a blank line before the first and the end of the
  file run the file. Off, nothing changes (the next statement, or "No statement to run here").
- **Inlay hints with column names** (`hints`, gpui-free, on `script`'s lexer and `complete`'s
  scope: aliases, CTEs with or without their column lists, subqueries in `FROM`, a query in
  brackets). Four kinds, a `weep.database.hints.*` key each, on by default:
  - `insertValues`: in `INSERT ... VALUES`, `name:` before each value of each row, from the column
    list, or where it is left out from the table's columns in the catalog. SQLite's
    `INSERT OR ... INTO` and `REPLACE INTO`, PostgreSQL's `INSERT INTO t AS x` and `OVERRIDING ...
    VALUE`, `ON CONFLICT` after the rows.
  - `insertSelect`: in `INSERT ... SELECT`, the same before each select item that is not already
    called so (`o.id` into `id` gets none). This is WEEP's reading of the extension's
    "column names in select" switch.
  - `star`: after `*`, `t.*` and `s.t.*` in any select list (subqueries, CTE bodies, `CREATE
    VIEW ... AS`), the columns it stands for, comma-separated; the editor draws such a hint of the
    text before it as `*: id, name, email`, as it does a type, and cuts a long list at its hint
    limit.
  - `setOperations`: in `UNION`, `INTERSECT` and `EXCEPT` (with `ALL` or `DISTINCT`), the first
    query's column names (its aliases, its columns, its `*` expanded) before the later queries'
    items, at every query level, a first query in brackets included; an item already called so
    gets none, nor does one whose first-query column is an expression without an alias.
- **Silent unless sure**, as the inspections: no hint for an unknown table or one whose columns
  were not read, a view read without its columns, a table function, a virtual table (hidden
  columns), a table with a generated column when the list is left out (each engine counts those
  its own way), PostgreSQL's `(a.b, c)` field lists, more values or items than columns (fewer, as
  while typing, get theirs), a `*` beside `USING` or `NATURAL` (those merge a column; `t.*` still
  gets its hint), DuckDB's `* EXCLUDE`/`REPLACE`, `BY NAME` and `CORRESPONDING`, a later query
  holding a `*`, `INSERT ... (SELECT ...)` and `INSERT ... WITH`. Names follow the dialect: a
  PostgreSQL unquoted name folds to lower case, a quoted one is exact.
- **In the app**: worked out with the inspections, off the main thread, 500 ms after an edit rests,
  when a catalog changes or the file gets another connection, and when a hint switch or
  `editor.showInlayHints` changes; only for a file with a connection, from the store's catalog
  (the cache's before a connect), never connecting. They are set as the document's inlay hints
  and drawn by the editor's own inlay hint rendering, so they take the server hints' metrics and
  colours in the Fleet skin and their whole cells in the tui skin (`docs/tui-skin.md`), and
  `editor.showInlayHints` off hides them. No new size or colour. The five keys are on the Settings
  page under Tools, "Databases" (the four hint rows greyed while `editor.showInlayHints` is off).
- **Tests**: `hints`' own (each kind, CTEs and subqueries, every quoting of the three dialects'
  lexers, the switches, the silent cases, a test at every char of a broken script in all three
  dialects); `tests/hints.rs` against the real SQLite, and DuckDB with its feature: a `*`'s hint is
  the engine's own result columns, an insert's values land in the columns hinted, a union's
  columns are the first query's; `script`'s and `console`'s for the run; `weep-settings`' for the
  keys' defaults.

**Left.**
- A subquery's or CTE's columns come from `complete::Stmt::select_columns`, which takes no
  account of `USING`/`NATURAL` inside it nor of an `INSERT`'s target beside it: a `*` over such a
  subquery can name a merged column twice (no test covers it).
- A hint is not clickable and has no tooltip (the column's type could go there).
- Seen 2026-12-20 under `xprobe.py` on SQLite, both skins: before a connect only the hints the
  text alone gives (column lists, `who:`); after the first run's connect and catalog read the
  `INSERT` without a list and the two `*`s get theirs; with the run setting on, Ctrl+Enter on the
  second blank line after the last statement ran the file from its first statement and stopped
  at its error. Not seen: PostgreSQL and DuckDB in the app, the Settings page's rows, a settings
  switch changed live, the light theme.
- With the run setting on, a run from a blank line runs the file without asking, as the
  extension does; DataGrip itself asks. No confirmation was added.
- DuckDB's `INSERT INTO t BY POSITION`, `SELECT * EXCLUDE` (whose remaining columns could be
  given), PostgreSQL's `RETURNING *` and `TABLE t`, SQLite's `VALUES` as a query: no hints.

### Step 15: MySQL

**Built** (2026-12-20; library `mysql` with `connections`, `url`, `session`, `script`, `complete`,
`inspect`, `edit`; app `database_tool.rs`, `workspace/console.rs`, `data_grid.rs`,
`workspace/databases.rs`). MySQL and MariaDB as the fourth database, through every layer the
other three have, on `mysql_async` 0.37 (MIT or Apache-2.0; no TLS, its zlib in Rust, so no C
library): the same tokio runtime on the session's own thread as PostgreSQL's, a cancel and a
page's stop over a second connection as easily, and one crate where the sync `mysql` would wrap
the same `mysql_common` in a blocking layer of its own. It brings 17 crates, all MIT or Apache-2.0
(`mysql_common`, `sha1`, `sha2`, `lru`, `twox-hash`, `keyed_priority_queue`, ...). The release
binary (Linux, x86-64, no `duckdb` or `sql`) grows by 1.25 MiB, from 103,724,704 to 105,035,136 bytes
(1.3 %; measured against the same tree with the session's MySQL part stubbed out), so MySQL is
compiled in without a feature.

- **Drivers and URLs.** DataGrip's ids: `mysql.8` (its current MySQL driver, the one the
  extension's quick add names) and `mariadb`, two drivers on one session; DataGrip's `mysql`
  (Connector/J 5.1's) and `mysql.base` are read as `mysql.8` and written back so. Port 3306.
  `mysql://` and `mariadb://`, each also with `jdbc:`, of libpq's URI form; either scheme stands
  for either driver. A host that is a path, or a `socket` property, is a Unix socket; any other
  property goes through the crate's own reader of a URL's query, so one it does not know is an
  error naming it (as for PostgreSQL). `Auth::Pgpass` is refused; the password rules are
  PostgreSQL's (decision 2).
- **The session.** Connect (10 s at most; `program_name` WEEP among the connection's
  attributes; the host as named, never the socket the server says it also has), the product and
  version from `VERSION()` (`MariaDB 11.4.13`, `MySQL 8.4.11`), `COM_PING` as the keep-alive,
  `readOnly`, `isolation`, `timeZone` and `startupScript` at the connect. A page: a statement that
  only reads is stopped with `KILL QUERY` from a second connection of the session's own once the
  page is full, and what was sent already is dropped; one that writes runs to its end. Cancel is
  `KILL QUERY` on a connection of its own from any thread (a sleeping `SLEEP()` is not stopped
  with an error by MySQL; a lock wait is). The `UPDATE` count is of the rows found
  (`CLIENT_FOUND_ROWS`), so setting a value a row already holds still counts the row.
- **Results kept for their pages**: the result is left open on the connection and read a page at
  a time (the crate reads on from a result the connection has pending), so the connection runs
  nothing else meanwhile: as for DuckDB, an open one is read to its end before any other
  request, the keep-alive waits, and one dropped unread (its tab's next run, its close) is
  stopped with `KILL QUERY` and its rest dropped before the next statement.
- **Transactions.** The state is the server's: `SERVER_STATUS_IN_TRANS` in the last OK packet
  (after an error, which carries none, a `DO 0` asks again). A failed statement leaves the
  transaction as it was, so there is no failed state and no savepoint round each statement.
  Manual mode opens none before what MySQL commits by itself (a definition, `TRUNCATE`,
  `LOCK TABLES`, `GRANT`, `SET TRANSACTION`, ...), and the state after such a statement is idle.
  The user's own savepoints and `BEGIN` run as typed.
- **Notices** are the server's warnings and notes (`SHOW WARNINGS` after a statement the server
  counted some for), with their level and number.
- **Errors** carry the server's error number (`1146`), not the SQLSTATE; a syntax error's place
  is found from the server's words (`near '...' at line 2`, MariaDB's cut with `...` too).
  `1045` and `1698` ask for the password again.
- **Values.** Integers (unsigned ones past `i64` as exact text), `DECIMAL` as exact text, `FLOAT`
  and `DOUBLE`, `BIT(1)` a boolean and a wider `BIT` its number, binary strings, `BLOB`s and
  spatial values as bytes (a geometry's SRID then its WKB), `ENUM` and `SET` as text, `JSON`,
  dates and times (a zero date `0000-00-00` among them) as the server's text. A column's type
  is the protocol's in the catalog's spelling (`int unsigned`, `decimal(10,2)`, `varchar`); the
  protocol does not tell `TEXT` from `MEDIUMTEXT` nor `BOOLEAN` from `TINYINT`.
- **The catalog**, from `information_schema` in eight statements whatever the number of
  databases: the databases are the catalog's schemas (no level above them; `mysql`,
  `information_schema`, `performance_schema` and `sys` the system's; with none chosen the
  connection's own is loaded), tables and views (a view's query), columns (type as declared,
  not null, default as an expression, a generated column's expression, comment), the primary
  key (no name: it is always `PRIMARY`), unique keys, foreign keys with their actions, the
  indexes no key owns (a prefix as `note(10)`, MySQL 8's functional parts as their
  expression), checks (MySQL from 8.0.16 through the constraint's name, MariaDB through its
  table; none on an older server), triggers (their statement written back as a `CREATE TRIGGER`)
  and routines (their arguments, what a function returns, the body with its head put back).
  MariaDB's sequences are the schema's sequences, not tables; MySQL has none.
- **Scripts** (`script`'s MySQL dialect): backtick names, `"` and `'` strings with backslash
  escapes, `#` comments, `--` a comment only with white space after it, `/*! ... */` and
  `/*+ ... */` sent as part of the statement, `DELIMITER` lines (MySQL's client's: on a line of
  their own, the line no statement, the new delimiter ending a statement whatever is open), and
  without a `DELIMITER` a procedure's, function's, trigger's or event's `BEGIN ... END` body kept
  whole, its `IF`, `CASE`, `LOOP`, `WHILE` and `REPEAT` blocks followed (`IF(...)` and
  `REPEAT(...)` as functions told from them by where they stand).
- **Completion and inspections**: the dialect's rows (`SHOW TABLES`, `USE`, `CALL`,
  `REPLACE INTO`, `LOAD DATA`, `DELIMITER`, ...; `ON DUPLICATE KEY UPDATE`, index hints, `FOR
  UPDATE`; `REGEXP`, `DIV`, `XOR`; MySQL's common functions), names quoted in backticks where they
  need it, `"` read as a string, `dual` no unknown table, `_rowid` no unknown column.
- **Editing** by `org_table` and `org_name`, the protocol's origin of each result column: a
  result is editable where they name one table of the catalog with its key among the columns.
  MySQL has no `RETURNING` (MariaDB's has none on `UPDATE`), so the grid keeps the values as
  typed after a submit; an empty added row is `INSERT INTO t () VALUES ()`; a text with a
  backslash goes as `_utf8mb4 X'...'`, which reads the same whatever `NO_BACKSLASH_ESCAPES` says;
  bytes as `X'...'`; a column of a view, a join and MariaDB's derived table are read-only (MySQL
  8 merges a plain derived table and names the base table, whose rows they then are).
- **The app**: the drivers in the Database tool's tree and its notes (`MariaDB 11.4.13`), a
  qualified name and a table's `SELECT` in backticks, the console's status item by the
  driver's name, the connections file's first comment naming the ids. Nothing of it differs by
  skin, so the tui skin has it as it has PostgreSQL.
- **Tested** against real servers (`tests/mysql.rs`): a scratch MariaDB (`mariadb-install-db`
  and `mariadbd`) or MySQL (`mysqld --initialize-insecure`) in a temporary folder, its socket
  and port there, the user made by WEEP's own session as `root` over the socket; skipped without
  them. Run 2026-12-20 on MariaDB 11.4.13 and MySQL 8.4.11 (nixpkgs; `mysql80` has left
  nixpkgs), both passing: connect over TCP with a password (MySQL 8.4's `caching_sha2_password`
  without TLS included) and over the socket, every value kind above, 25 page stops each followed
  at once by a statement, a cancelled lock wait in a session and in a worker, a connection
  killed under a worker, the idle disconnect, the catalog of each kind of object, manual
  transactions with an implicit commit and savepoints, warnings, kept results, and a submit.
- **In the revisit's other steps** (2026-12-20, after they were merged):
  - *Open DDL* (step 9): `SHOW CREATE TABLE` (followed by `SHOW CREATE TRIGGER` of each of the
    table's triggers), `VIEW`, `PROCEDURE` or `FUNCTION` (by `information_schema.ROUTINES`'
    type), `TRIGGER` and MariaDB's `SEQUENCE`; the server writes a table's and a trigger's name
    without its database, a view MySQL writes with it. An index has no `SHOW CREATE`, so its
    `CREATE [UNIQUE | FULLTEXT | SPATIAL] INDEX` is put together from
    `information_schema.STATISTICS` (prefix lengths, `DESC`, MySQL 8's functional parts); the
    primary key is sent to the table's statement. A read needs no guard inside a transaction:
    `SHOW` commits nothing and a failed one leaves the transaction as it was. Tested on both
    servers as PostgreSQL's is: every definition read, the database dropped and made again,
    the definitions run, the catalogs equal.
  - *History* (step 11): `history::secret` reads both drivers with MySQL's forms and lexer.
  - *The form and import* (step 12): `mysql.8` and `mariadb` rows (a server, port 3306, no
    `pgpass`); DataGrip's `mysql`, `mysql.8`, `mysql.cloud_sql.8`, `mariadb` and its variants
    import as the two drivers, from a project and from the clipboard, either scheme for either.
  - *Files* (step 13): a new table's types (`BIGINT`, `DOUBLE`, `DECIMAL(p,s)` up to 65 digits
    else `DOUBLE`, `BOOLEAN`, `DATE`, `TIME(6)`, `DATETIME(6)` (not `TIMESTAMP`, which ends in
    2038 and moves with the time zone), `LONGTEXT`, `LONGBLOB`); names in backticks in the
    import and in an `INSERT` export. MySQL commits before a `CREATE TABLE`, so an import that
    makes its table makes it before its transaction and drops it again when it fails or is
    cancelled. Tested on both servers: 1,234 rows in three batches, a key refused at row 700
    with the table gone, a cancel, an import through a worker.
  - *Hints and Reveal* (step 10, step 9): on MySQL's lexer (backticks, `"` strings, `#`
    comments, `REPLACE INTO`), tested.
  - *The MCP server* (step 14): a statement is read with its connection's lexer; `SHOW`,
    `DESCRIBE`, `DESC` and `HANDLER` read data, `LOAD DATA` and `LOAD XML`, `REPLACE`, `LOCK
    TABLES` and `UNLOCK TABLES` write data, `SET @var` of user variables alone reads, any
    other `SET` (a system variable, `NAMES`, a password) stays unknown, a schema change; a
    preview quotes in backticks.

**Left.** `~/.my.cnf` is not read. A JDBC URL's Connector/J properties other than `sslMode` and
`useSSL` (read since step 16), `serverTimezone` say, are errors, not read or passed over. A count or a later page reads the open result on the client, and any other
statement reads it to its end first (a large result is held in memory, as DuckDB's). A
`SLEEP()` cancelled returns `1` as MySQL has it, not an error. The type of a result column is the
protocol's, so a `TINYINT(1)` shows as numbers, not booleans. Spatial values show as bytes, not
as text (`ST_AsText` gives it). Only the first result set of a `CALL` shows. The statement's
`end` after a delimiter of more than one char points at its first char. An imported timestamp
written `2024-01-31T10:00:00Z` is refused by MySQL (its `Z`); the import names the row. An Open
DDL text is the server's, with its `DEFINER`, so it runs again as written only for a user who
may name that definer. Seen on screen on MariaDB 11.4 (step 17: the tree, a run, the grid's
editing) and MySQL 8.4.11 (the lanes joined: the tree and a run over `verify-full`, both
skins); not seen: the form's MySQL rows, Open DDL, a password prompt (the scratch users had
none). A table named `lines` must be quoted in MySQL (`LINES` is a reserved word): the server's
1064 said so on screen, as it should. `LOAD DATA LOCAL` is
refused by the crate (no handler is set). Events, MariaDB's packages, users and grants are not
read. An open result that a statement then reads to its end holds its locks meanwhile. MySQL 5.7
and MariaDB before 10.2 were not tried (`GENERATION_EXPRESSION`, `CHECK_CONSTRAINTS`).

### Step 16: encrypted connections and SSH tunnels

**Built** (2026-12-22; library `tls`, `ssh`, `connections`, `pg`, `mysql`, `session`, `secrets`,
`form`, `datagrip`; app `database_store.rs`, `workspace/databases.rs`, `connection_form.rs`,
`database_tool.rs`, `workspace/connection_forms.rs`, `workspace/mcp.rs`, `main.rs`). Until now a
connection's `ssl` and `ssh` were read and refused at the connect, so a managed PostgreSQL or
MySQL that requires TLS could not be reached at all.

- **The library: rustls.** `tokio-postgres` takes any TLS through its `TlsConnect` trait, and
  `pg.rs` dials its own socket already; `mysql_async` has rustls behind a feature. rustls on ring
  was in the tree through ureq (DuckDB's download), so the two drivers' TLS adds
  `tokio-rustls` and `rustls-native-certs` (the system's roots: the certificate files on Linux,
  `security-framework` on macOS, `schannel` on Windows, no C library): six crates new to the
  lock file (with `openssl-probe` and `security-framework-sys`), all MIT or Apache-2.0, the
  rest of the TLS stack ISC, Apache-2.0 or CDLA-Permissive (webpki-roots); no GPL crate
  (`cargo metadata`; `self_cell`'s "Apache-2.0 OR GPL-2.0-only" was there before). OpenSSL
  through `native-tls` would be a C library macOS and Windows lack. The release binary (Linux,
  x86-64, default features, unstripped) grows by 1,005,448 bytes,
  from 159,176,872 to 160,182,320 (0.96 MiB, 0.6 %; measured against `bfc6518` built the same
  way), so it is compiled in without a feature.
- **The modes are the clients'.** `ssl.mode` is libpq's `sslmode`: `disable`, `allow` (in the
  clear first, encrypted where the server refuses that), `prefer` (encrypted where the server
  takes it, in the clear where it does not or the handshake fails, as libpq does), `require`,
  `verify-ca`, `verify-full`; MySQL's `DISABLED`, `PREFERRED`, `REQUIRED`, `VERIFY_CA` and
  `VERIFY_IDENTITY` are read as their twins (written back in libpq's words), and the form shows
  each driver's own (MySQL's has no `allow`). A connection with no `ssl` is `prefer`, both
  clients' default: before, it was always in the clear. `require`, `prefer` and `allow` check no
  certificate, but `require` with a CA file is `verify-ca`, as both clients have it. A CA file
  (PEM, or one DER certificate) or, where none is named, the system's roots (libpq's
  `sslrootcert=system`); a client certificate and key (PKCS#8, PKCS#1 or SEC1). A Unix socket is
  never encrypted. The handshake's signatures are always checked.
- **No secret in the file.** A client key is a file; an encrypted one is refused with the
  `openssl pkey` line that decrypts it (its passphrase would be a secret to keep, and reading
  one needs PKCS#5's crates). An SSH key's passphrase and an SSH password are kept in the
  keyring as passwords are (below).
- **The URL's kin.** `sslmode`, `sslrootcert`, `sslcert`, `sslkey` in a URL or the properties,
  MySQL's client's `ssl-mode`, `ssl-ca`, `ssl-cert`, `ssl-key` (also with `_`), Connector/J's
  `sslMode` and `useSSL`, are the connection's `ssl` (`connections::ssl_of_params`), the row's own
  `ssl` over them field by field; they no longer go to the driver as parameters.
- **PostgreSQL** (`pg.rs`): the session sends the `SSLRequest` on its own socket and shakes hands
  with rustls, then hands the encrypted stream to `tokio-postgres` (as `sslnegotiation=direct`, so
  the crate takes it as it is) with the server certificate's `tls-server-end-point` hash, so SCRAM
  binds to the channel (`SCRAM-SHA-256-PLUS`, RFC 5929: the certificate hashed by its signature's
  hash, read from its DER). `Sniff`, which keeps the transaction status, reads inside the
  encryption. A cancel goes over a connection encrypted as the session's. `allow` and `prefer`
  try again the other way after pg_hba.conf's refusal of the first, as libpq does.
- **MySQL and MariaDB** (`mysql.rs`): through the crate's rustls, fed the CA or the system's
  roots, the client's files and the name to check; a cancel's and a page stop's second
  connection encrypted as the first. The crate's `VERIFY_CA` misreads rustls 0.23's error
  (`NotValidForNameContext`'s words are not the `NotValidForName` it looks for), so where a mode
  checks the certificate the session first shakes hands on a connection of its own (the server's
  greeting, an `SSLRequest`, the handshake with `tls`' checks: `tls::probe`): a refusal is said in
  WEEP's words, and `verify-ca` learns a name the certificate holds and checks against it.
  `PREFERRED` goes on in the clear where the server has no TLS; `allow` tries TLS after the
  clear is refused (3159, or 1045 for an account made `REQUIRE SSL`). An account made `REQUIRE
  X509` refuses a connect without a client certificate as a wrong password does (1045): the words
  say both.
- **Words a user can act on** (`tls::Tls::explain`), each tested against a real server: "the
  server's certificate is not signed by the authority of the CA file `…`: name the CA that signed
  it (`ssl.ca`), or choose `require` to encrypt without checking it"; "the server's certificate
  is not for `127.0.0.1` (it names localhost): connect by a name it holds, or choose `verify-ca`
  to check its authority alone"; "the server at …:… does not take encrypted connections (`ssl` is
  off in its configuration): turn it on there, or choose `prefer` or `disable`"; PostgreSQL's
  "connection requires a valid client certificate: name the client certificate and its key
  (`ssl.cert`, `ssl.key`)" (not taken for a wrong password, nor is pg_hba.conf's refusal: neither
  asks for the password again); a key without its certificate; a file that is not there; an
  expired or not yet valid certificate; a client certificate the server refused.
- **SSH: the system's `ssh`, not a library** (`ssh.rs`). `ssh -N -T -v -L
  127.0.0.1:<local>:<host>:<port> <ssh host>` as a child of the session, ended with it. It costs
  no crate and is the user's own client: their `~/.ssh/config` (aliases, `ProxyJump`,
  `IdentityFile`, certificates), their agent (OpenSSH's, 1Password's, gpg-agent's, Windows' own
  service), their known hosts in every form OpenSSH writes them (hashed, `@cert-authority`), FIDO
  keys; it is on macOS and on Windows 10 and 11 (the "OpenSSH Client" feature). A Rust client
  (`russh`) would be some thirty crates of cryptography and know none of the user's
  configuration. Options: `ExitOnForwardFailure`, `StrictHostKeyChecking=yes`,
  `ServerAliveInterval=15` with `ServerAliveCountMax=3`, `ConnectTimeout=10`,
  `NumberOfPasswordPrompts=1`, `PermitLocalCommand=no`, `ControlPath=none` (the tunnel is the
  session's own, not a master's); `-p`, `-l`; `-i <key> -o IdentitiesOnly=yes` for `auth: key`;
  password or keyboard-interactive alone for `auth: password`. The tunnel is up when `-v` says its
  forwarding listens; a free local port is picked where `localPort` is unset (once more if
  another took it meanwhile). The driver dials the tunnel's end (`ServerTarget::via`) and checks
  the certificate against the host the connection names, so TLS goes end to end through it.
- **Host keys are OpenSSH's to check, never trusted silently.** An unknown host ends the connect
  with `ErrorKind::HostUnknown` and the key's type and fingerprint as `ssh -v` saw them; the
  workspace asks ("Connect to … through SSH?", the host, its key's fingerprint, "Trust it only
  where that is the host's own key", Trust and Connect, Cancel), and on yes `ssh::trust` reads the
  key again with `ssh-keyscan`, adds it to the user's known hosts file (`ssh -G`'s
  `UserKnownHostsFile`, the host as `HostKeyAlias` or `HostName` with `[host]:port` off port 22)
  only where its fingerprint is the one shown, and connects again. A changed key is refused:
  "the SSH host `…` shows another key than the one in your known hosts: someone may be in between,
  or the host was rebuilt. If you know it was, remove the old key (`ssh-keygen -R …`) and connect
  again".
- **Secrets through WEEP's own askpass.** `ssh` runs WEEP's executable as `SSH_ASKPASS`
  (`SSH_ASKPASS_REQUIRE=force`, `WEEP_ASKPASS=1`): `main` answers before anything else
  (`ssh::askpass_main`), handing over the secret the session was given (`WEEP_SSH_SECRET`, in that
  child's environment alone) and answering a yes-or-no question no. With no secret it says on
  `ssh`'s standard error what was asked, the connect ends with `ErrorKind::SshSecret`, and the
  store asks in the password dialog ("SSH asks: Enter passphrase for key '…'", the field "SSH key
  passphrase" or "SSH password"); one `ssh` did not take is asked for again. The secret is kept by
  the connection's `savePassword` after the tunnel took it: in the keyring as
  `weep://connection/<key>/ssh` for the tunnel's account (`user@host:port`, and the key file for
  a passphrase), in WEEP's memory, or nowhere; a refused one is forgotten.
- **A tunnel that ends is a lost connection**: `Session::lost` asks the tunnel first, so the
  worker ends with "the SSH tunnel through `…` ended: <ssh's last words>" and the next request
  connects again, as for a server that went away.
- **The form** (step 12's): for a server, "Encryption" as chips in the driver's words, then
  where it encrypts the CA file ("the system's roots" as its placeholder), the client
  certificate and key; "Through an SSH tunnel" and, ticked, the SSH host ("a host, or an alias of
  ~/.ssh/config"), port, user, "SSH authentication" (Agent and config, Key file, Password), the
  key file, the local port ("any free one"). A URL's `sslmode` and its kin fill the encryption's
  fields, so they stay when the fields are edited away from the URL. `prefer` with no file
  writes no `ssl`; a certificate without its key, an SSH tunnel without a host, a key
  authentication without a key, a port that is no number are each said at their field.
- **The importers**: DataGrip's URL keeps `sslmode` and its kin as the connection's `ssl` (a URL
  with no other parameter becomes the fields); a data source's `<ssl-config>` (its `ca-cert`,
  `client-cert`, `client-key`, `mode`, where `enabled`) and an `<ssh-properties>` that names its
  `proxy-host`, `proxy-port`, `user`, `auth-type` (`OPEN_SSH`, `KEY_PAIR`, `PASSWORD`) and
  `key-file` are read; an SSH configuration of DataGrip's own folder (`ssh-config-id` alone) is
  not in the project and is said in the notification. These elements' names are DataGrip's as
  the lane knew them, not checked against a file DataGrip wrote (none was on the machine; the
  probe's help pages name the settings, not the XML). Copy and paste carries `ssl` and `ssh` as
  every key of a row.
- **Said where it is cheap**: the explorer's note of an open connection (since the lanes were
  joined "PostgreSQL 17.12, TLS, SSH" in the row and "vault: PostgreSQL 17.12, TLS 1.3, SSH
  bastion" in its tooltip; a closed one's server alone), the log's "connected to … (TLS 1.3, SSH …)",
  Test Connection's words, and the MCP server's `list_connections` and `test_connection`
  (`server`). `ServerInfo::tls` and `tunnel` are this run's, never written to the per-user file.
- **The MCP server** connects through the store, so its tools gain both with no second path: a
  tunnel's passphrase or an unknown host is asked in the workspace as the password is. Since the
  lanes were joined its `create_connection` and `edit_connection` take `ssl` and `ssh` too ("The
  two lanes joined").
- **Tested** against real servers (`tests/secure.rs`, everything in a temporary folder: a scratch
  CA, server and client certificates and a second CA made with `openssl`, ECDSA P-256; the server
  certificate names `localhost` alone). PostgreSQL 17.12 (nixpkgs' `postgresql`): every mode against
  a cluster that encrypts (pg_hba.conf lets `weep` in encrypted only, `clear` in the clear only,
  `certuser` by certificate) and one that does not; `verify-full` by name, `verify-ca` whatever
  the name, a wrong CA, a wrong host name, the system's roots, a missing, a right and another
  authority's client certificate, a key without its certificate, a missing CA file, a cancel over
  TLS, a worker's first event; `pg_stat_ssl` says each session's encryption. MariaDB 11.4.13 and
  MySQL 8.4.11 (`--ssl-ca`, `--ssl-cert`, `--ssl-key`; without TLS `--skip-ssl` and
  `--tls-version=`): every mode, `REQUIRE SSL` and `REQUIRE X509` accounts, a wrong CA (also for
  `VERIFY_CA`), a wrong host name, `VERIFY_CA` by `127.0.0.1` against a certificate for
  `localhost`, the client certificate, a cancel whose second connection must be encrypted;
  `Ssl_cipher` says each session's encryption. SSH (OpenSSH 10.6, nixpkgs' `openssh`): a scratch
  `sshd -D` on a high port, run by the test's own user with its own host key and authorized keys
  (it runs unprivileged here), an `ssh-agent` holding one key, and `ssh` a wrapper with `-F` and
  a scratch configuration (an alias `agent-host`, its own known hosts file; OpenSSH reads `~/.ssh`
  from the account's home whatever `HOME` says, so the real one is never read or written): an
  unknown host asked about with the fingerprint `ssh-keygen -l` prints, a wrong fingerprint not
  trusted, the key added as `[127.0.0.1]:<port>` through the alias, PostgreSQL `verify-full`
  through the tunnel by the database's own name, a key file without a passphrase, one with (asked
  for, refused when wrong, taken when right) through WEEP's askpass (built as weep-db's example
  `askpass`, the code the app's `main` runs), a password `sshd` does not take, a changed host key,
  and a tunnel killed under a worker ending it as lost.

**Left.** An encrypted client key (PostgreSQL's `sslpassword`) is refused, not read. libpq's own
files (`~/.postgresql/root.crt`, `postgresql.crt`, `postgresql.key`) and its `PGSSLMODE` are not
read; `sslnegotiation=direct` (PostgreSQL 17's TLS without the `SSLRequest`), CRLs and
`ssl_min_protocol_version` are not offered. A Unix socket's `ssl` is ignored. `allow` for MySQL
retries on any 1045, a wrong password too (twice the refusal). The form has no field for an SSH
secret (the prompt asks; since the lanes were joined its Test Connection asks too, "The two
lanes joined"). The tunnel's `ssh` takes the user's
configuration as it is: a `LocalForward` of theirs for the host is set up too, and `BatchMode yes`
there turns the askpass off. A key added on "Trust" is written unhashed whatever
`HashKnownHosts` says. A host behind a `ProxyJump` is not reached by `ssh-keyscan`, so its key is
not trusted from WEEP (the words say to connect once in a terminal). (The MCP server's
`create_connection` and `edit_connection` took no `ssl` or `ssh`: they do since the lanes were
joined.) `SSH_ASKPASS_REQUIRE` needs OpenSSH 8.4 or later. Not run on macOS or Windows
(`docs/platform-checks.md`); `tools/windows/cross.sh` was not run (no rustc source tarball here,
and none was downloaded).

### Step 17: the leftovers of 2026-12-22

**Built** (2026-12-22, after the owner asked for "any other database work needed"; library
`hints` (joins), `weep-mcp`'s `tools` and `host`; app `workspace/sql_complete.rs`,
`workspace/mcp.rs`, `workspace/databases.rs`, `import_form.rs`, `workspace/tables.rs`,
`data_grid.rs`; settings `weep-settings/src/sql.rs`). SQL Server is not wanted (the owner,
2026-12-22) and was not started.

- **The joins' cardinality hints** (step 10's fifth kind, `hints::Kind::Join`). What the
  extension's four switches show was read from its bundled DataGrip's own declarations, not
  its code: the inlay provider `sql.join.cardinality.hints` with an option per join type, and
  its description, "the numerical relationship between rows of one table and rows in the
  other" (one to one, one to many, many to many, and an optional side where the referring
  column is nullable). WEEP's form is its own: UML's multiplicities, `1`, `0..1` or `0..n` for
  each end, joined by `↔`, before the joined table: `JOIN 1 ↔ 0..n orders o ON ...` reads "a
  row of `orders` meets exactly one of the earlier table's; a row of the earlier table meets
  any number of `orders`'". An end is `0..n` unless the columns its side equates hold a
  primary key, a unique key or a unique index with no `WHERE`; then `0..1`, and `1` where the
  other side's columns are exactly a foreign key into those, all `NOT NULL`. The condition
  must be `ON a.x = b.y [AND ...]` with every equality between the joined table and one
  earlier table, or `USING (...)` with exactly one earlier table having the columns; anything
  else (an `OR`, a constant, a function, brackets, an unqualified column, a subquery, a CTE,
  a table function, a table whose columns were not read, `NATURAL`, `CROSS`, DuckDB's `ASOF`,
  `POSITIONAL`, `SEMI`, `ANTI`) gives none. Four switches, on by default as the extension's:
  `weep.database.hints.innerJoin`, `leftJoin`, `rightJoin`, `fullJoin`, on the Settings page
  under "Databases". The relationship is the schema's declared one: SQLite does not enforce a
  foreign key unless `PRAGMA foreign_keys` is on, and the hint says what the schema says.
- **The MCP server's two missing tools.** `query_history` (a connection's runs, newest first,
  as `history::recent` gives them: the text, when, how long, what it gave and a failure's
  code; `search`, `limit` up to 1,000, `distinct`; needs read data, a statement's text being
  able to hold values) and `import_file` (a CSV, TSV, Parquet or spreadsheet file inside the
  workspace into a table: columns by name through `import::auto_map`, checked whole by
  `import::check`, all rows in one transaction through the worker; the table must exist, or
  `create` makes it from the file's inferred types; `delimiter`, `header`, `sheet`; needs read
  schema and change data, and change schema with `create`). The card shows the import's
  statements as a run's card shows its SQL: the `CREATE TABLE` with its types and the
  `INSERT`'s columns, or for an existing table the `INSERT` and "its columns matched by name".
  `Host` gained `history` and `import`; the app answers the first from the history file off
  the main thread and the second through `DatabaseStore::import`, a notification saying what
  an agent imported, the catalog read again.
- **An agent's client in the app's terminal** (2026-12-22, `xprobe.py` displays 360 to 362, a
  release build, a SQLite workspace, `weep.database.mcp.enabled` on). The `claude` CLI was not
  run (it would start an agent on the owner's account); a scripted client of some 130 lines of
  Python's standard library speaking the Streamable HTTP an agent's client speaks was started
  from a terminal opened inside the running app, taking `WEEP_MCP_URL` and `WEEP_MCP_TOKEN`
  from that terminal's environment. Exercised: `initialize` (protocol 2025-06-18),
  `notifications/initialized` (202), `tools/list` (all 14 tools), a request without the token
  (401); with every permission `allow`: every tool once (list, test, create and edit a
  connection, schemas, objects, a description, a preview, `run_sql`, `fetch_rows`,
  `export_result` to `out/customers.csv`, `query_history` twice, `import_file` creating a
  table and into an existing one, `cancel`), none asked; with `ask` (the default): cards
  answered Allow (`test_connection`, `list_schemas`, `query_history`, `import_file` with
  `create`), Deny (a `DELETE`, which never ran: the row is there), and no answer (a preview,
  denied after 120 s); with every permission `deny`: each gated tool refused at once with its
  setting's key, `list_connections` and `cancel` answering. The permissions were changed in
  the running app's settings file between the phases and taken at once. The cards and the
  agent's notifications were seen in both skins; the import card (which before this step had a
  title too long for the card, "Make the table ... and import ... into it", cut at the right
  edge) now says "Import people.csv" and shows the statements. Not exercised: a real agent
  (Claude Code or another) choosing tools by itself; `.mcp.json` written by the action and read
  by a client; a terminal opened before the server started; a password prompt for an agent's
  connect; PostgreSQL, DuckDB or MySQL behind the server in the app (the library's tests cover
  them through `weep_db`).
- **MySQL and MariaDB on a screen** (MariaDB 11.4.13, a scratch server from
  `nix-shell -p mariadb`, both skins): the Database tool's tree (the connection's note
  "MariaDB 11.4.13", the current database `shop` loaded, Tables 3, Views 1, the other
  databases "not loaded", a table's columns with `int(11) not null`, `varchar(40)`), the
  console's runs (the join's hints `1 ↔ 0..n`, the `*` hints, result tabs, `NULL`s, a
  `decimal(6,2)`, dates), the grid's editing: a cell changed and submitted ("1 change submitted
  and committed"), the preview of an `UPDATE` changing the key, an empty added row's
  `INSERT INTO ... () VALUES ()` refused by the server with `[1364] Field 'id' doesn't have a
  default value` and nothing written. Nothing needed fixing. A result's column type is the
  protocol's (`varchar` without its length beside the tree's `varchar(40)`), as step 15 says.
- **The quiet test's four points.** A database file git ignores below the root now counts
  ("What makes the tools show"): by plain use a defect, since Rails ignores
  `db/development.sqlite3` by default and such a workspace had no Database tool in Goto;
  seen in both skins on a git workspace holding only that file and `src/main.rs`. The other
  three are judgements and stay as built (the recommendation went to the owner with this
  step's report).
- **A CSV file's import with unsaved text.** The form's source is the file on disk while the
  table beside it is the editor's text, so with unsaved changes the form says "The file has
  unsaved changes: save it, and the import reads what the table shows" and Import waits; a save
  reads the file again (the count went from 2 rows to 3 on screen). Chosen over importing the
  editor's text: the import reads the file a batch at a time, and the plainest account of what
  is imported is "the file as saved". Seen in both skins.
- **Copy as Markdown and as SQL `INSERT`s** (`weep/grid/copy-as-markdown`,
  `weep/grid/copy-as-sql-inserts`): the export's text for the selection (more than one cell),
  else the loaded page, to the clipboard; under the export menu's formats in both skins, after
  a separator. Pasted into a SQL file the `INSERT`s got their column-name hints.
- **Already there**: `.sql` and `.csv`/`.tsv` have the expui file icons in the Fleet skin
  (`assets.rs`), so step 6's "Left" line for them was stale and is gone.
- **Tests**: `hints`' unit tests for the joins (each end, a nullable key, a default
  referenced key, a self join through a unique key, unique and partial unique indexes,
  `USING`, MySQL's backticks, PostgreSQL's folding, the silent cases, each switch, half-typed
  text in four dialects) and `common::join_cardinalities` against each engine's own catalog
  (SQLite and DuckDB in `tests/hints.rs`, PostgreSQL 17 in `tests/postgres.rs`, MariaDB and
  MySQL in `tests/mysql.rs`; SQLite's composite key column may be NULL, so its end is `0..1`
  where the others' is `1`); `tests/handshake.rs`'s two new tests over real HTTP (the history
  as the console keeps it, a secret never kept, search, distinct, limit, its permission; an
  import into an existing table and a new one, the card's statements, a refused one with
  nothing written, the refusals of `create` on an existing table, a missing table, a path
  outside the workspace, a missing file, a setting's deny); `workspace/databases.rs`' test of
  the ignored-file walk; `weep-settings`' defaults of the four keys.

- **The quiet test** (2026-12-22, `quiet.py` as the closing pass ran it, every scene with WEEP
  steps on fresh Fleet fixtures, under an execve trace): the build of `bfc6518` (the lane's
  base) and this step's, one after the other on displays 360 to 369, no Fleet shots (none on
  the machine), so builds were compared with each other. Each scene starts the same programs
  on both. Of 421 shots 364 are equal to the pixel; the 57 others are the moment Smart Mode's
  answers arrived (the status bar's `cargo check: checking ...`, a gutter mark in Goto's
  preview), the caret's blink, the terminal scenes' prompts and times, and the Settings pages'
  scroll bar thumb, shorter by the four join rows under "Databases". No database row, action
  or tool showed in the Rust fixture.

**Left.**
- A join hint with an extra condition beyond the keys (`AND o.status = 'x'`) is silent though
  its upper bounds hold; an unqualified column in `ON` is not resolved.
- The hint has no tooltip saying which key it read.
- The MCP history tool reads only the statements a SQL file ran; an agent's own statements are
  still not kept.
- An agent's import has no Cancel of its own (the connection's `cancel` tool stops a statement,
  not an import) and no progress for the agent.
- The ignored-file walk does not run again when a file is made outside WEEP (the index's own
  limit).

### The two lanes joined (2026-12-22)

Steps 16 and 17 were built side by side on `bfc6518` and joined in one tree; this is what only
showed once they met, and the pass over both.

**Built.**
- **The MCP server's `create_connection` and `edit_connection` take `ssl` and `ssh`**
  (`weep-mcp`'s `tools`: `apply_secure`, `loosens`), as objects of the file's own fields (`ssl`:
  `mode` in either client's words, `ca`, `cert`, `key`; `ssh`: `host`, `port`, `user`, `auth`,
  `key`, `localPort`), merged field by field on an edit, `null` removing one. Two rules. No secret
  passes through a tool: a key that names one (`password`, `passphrase`, `secret`, `token`) is
  refused anywhere in them, and an unknown key is refused with the list of known ones (so no
  OpenSSH option rides in), as is a host starting with `-`. An agent cannot loosen an existing
  connection: an edit is refused when the mode a connect works by
  (`ServerTarget::effective_ssl_mode`, new: `require` with a CA is `verify-ca`, a socket
  `disable`; `tls` uses it too) gets weaker, by the field or a URL's `sslmode`, when the CA of a
  connection that checks its certificate changes or goes, or when the tunnel is taken away; the
  words say the user does that in WEEP's form. Nothing of a host key is in a tool: an unknown host
  is the user's question, on screen, at the connect, as before. A new connection is the user's to
  look at in the file and the tree; the tools' descriptions name MySQL and MariaDB now
  (`mysql.8`, `mariadb`), which create already took.
- **The form's Test Connection asks what Connect asks, through the same dialogs**
  (`connection_form.rs`, `workspace/databases.rs`' `Asker`): an unknown SSH host's question
  (Trust and Connect adds the key through `weep_db::ssh::trust`, then the test goes on) and the
  tunnel's passphrase or password (a refused one asked again with `ssh`'s words). The dialogs'
  answers go to whoever asked, the store's connect or the form; a dialog that another replaces
  cancels its asker, which says "the SSH host was not trusted" or "no SSH passphrase or password
  was given" under the buttons (`database_store::cancelled_words`, the store's own words). The
  test reads the tunnel's secret as a connect does (typed in this form, this run's memory, the
  keyring under `/ssh`) and keeps a typed one the tunnel took where the connection's
  `savePassword` says (`DatabaseStore::keep_ssh_secret`, the connect's code), for a connection
  already in its file; a new one's is kept nowhere (it has no key yet).
- **An open SQL file keeps the only connection when another appears** (`workspace/console.rs`'
  `remembered`, tested): what a file without a choice of its own resolves to is remembered for it
  while it is open, so an agent's `create_connection` (or a paste, or a hand edit) no longer
  leaves it on "No connection"; a file opened afterwards is not guessed for, and the memory goes
  with the file's last editor (a preview tab another file replaces is closed).
- **The tree's note of an open connection is short** (`database_tool.rs`' `short_link`,
  `connection_tip`): "PostgreSQL 17.12, TLS, SSH" in the row, "vault via bastion: PostgreSQL
  17.12, TLS 1.3, SSH bastion" in its tooltip; the tui skin's rows got the tooltip too (a note
  its cells cut, or one that says less than the whole).
- **`import_file` and `list_objects` by a schema's name**: on PostgreSQL and DuckDB a schema's
  key is `database:schema`; a tool given `public` read no schema and found its tables missing,
  so `import_file` into an existing table said "there is no table" (found by the test below). A
  schema named by its name and not yet read is read by its key.

**Tested.** `tests/handshake.rs`: `ssl` and `ssh` written as the form writes them, every secret
and unknown key refused, each loosening refused with nothing written, what does not loosen
taken; `import_file` and `query_history` on a PostgreSQL 17 that takes `weep` encrypted only,
reached with `verify-full` directly and through an SSH tunnel (the connections made by
`create_connection`). `tests/secure.rs`: the join hints' shared check over a `verify-full`
session, a tunnelled one, and MariaDB's and MySQL's `VERIFY_IDENTITY`. The scratch servers moved
to `tests/scratch/mod.rs` for both crates; an `sshd` is one test's at a time (the `ssh` program
and askpass are the process's). `workspace/console.rs` and `database_tool.rs`' unit tests for
the two app changes.

**`postgres_sessions`' rare failure, found.** db-tls saw it fail once in 21 runs. With
`--nocapture` in a loop it failed at the third run, at `pages_and_cancel`: "a statement that
only reads is stopped once the page is full" took 20.04 s against a bound of 20. Timed inside,
the first row of `select i, repeat('x', 200) from generate_series(1, 200000000) i` came after
13.3 s and the cancel stopped it 3 ms later: a set-returning function in `FROM` is written whole
to a temporary file by PostgreSQL before its first row, so the bound timed the server's disk
(14 to 20 s here, over 20 under load) and not WEEP's stop. The test now puts the series in the
select list, where it streams, and bounds the stop at 5 s: 60 runs of 60 passed, each 4 to 8 s
in all (it was 17 to 21). Nothing in `pg.rs` changed; db-rest's build (without TLS) took as long
before, so it was not step 16's.

**DuckDB.** weep-db's tests ran once with `WEEP_TEST_DUCKDB_INSTALL=1` (the pinned 2.0.1 release
downloaded by `library::install` into a temporary folder, libstdc++ from nixpkgs' gcc on
`LD_LIBRARY_PATH`): every DuckDB test ran and passed, the join hints' shared check
(`a_join_s_cardinality_from_the_engine_s_own_keys`) included.

**Seen** (2026-12-22, a release build under `xprobe.py`, displays 420 and 421, scratch
PostgreSQL 17.12 and MySQL 8.4.11 with TLS, an `sshd` with an agent and a passphrase key): see
"What was seen", the rows marked "joined".

**The quiet test** (2026-12-22, `quiet.py` on every scene with WEEP steps, fresh Fleet fixtures,
under an execve trace): the release build of `bfc6518` (db-rest's) on displays 420 to 425 and
the joined tree's on 430 to 435, at once, each in a run of its own (`quiet.py` puts a second
build 20 displays up, outside the lane's), no Fleet shots on the machine, so the builds were
compared with each other. Every scene starts the same programs on both (`procs.json` equal
scene by scene; in all `.cargo-wrapped`, `bash`, `cargo`, `clear`, `dircolors`, `git`,
`harper-ls`, `less`, `ps`, `rust-analyzer`, its proc-macro server, `rustc`, `seq`, `sh`). Of 421
shots 382 are equal to the pixel; the 39 others: the terminal scenes' prompts (each run's own
fixture path, 21 shots) and the tab tooltip's path, the caret's blink and a smooth scroll caught
mid-way (6), the status bar's `cargo check: checking...` against `cargo check` (Smart Mode's
timing), the attach list's process list, the scroll bar's caret mark in `run-json` (played again
on both, the two shots were equal), and the Settings pages' scroll bar thumb (8), shorter by step
17's four join rows under "Databases". No database row, action or tool showed in the Rust
fixture. Idle, as step 16's reduced check: both builds on the probe fixture under `strace -f -e
trace=execve,connect,openat` for 30 s start the same programs (`git`, `cargo`, `rustc`; no
`ssh`), connect to nothing but the stand-in session bus and the system bus's socket, and open
the same certificate and TLS files (`ca-bundle.crt` and `libssl`, git's, in both); no `~/.ssh`
file, CA or key is opened.

**Left.**
- The tui skin's row still cuts "PostgreSQL 17.12, TLS, SSH" at the panel's default width (its
  cells are wider than the Fleet skin's text); the tooltip has it whole.
- An error's tooltip in the tree is one line and runs past the window's edge when long (the
  changed host key's words); older than these steps.
- An SSH secret typed in the form for a connection not yet saved is not kept at Save.
- `edit_connection` lets an agent point an existing tunnel at another SSH host or user; a host
  not in the known hosts is still the user's question, a known one is taken as the user's
  configuration has it.

### Step 18: the query plan and parameters

2026-12-27. The behaviour looked at is DataGrip's (the probe's reports); the sizes, words and forms are WEEP's.

**The plan, decided and built.** Explain Plan (`weep/database/explain`) and Explain Plan with Run
(`weep/database/explain-analyze`), on the statement at the caret or the selected one, in the SQL
editor's menu, Goto and the keymap (no chord of their own). `weep-db`'s `plan` reads each
database's answer into one tree: what a step does, to what, its estimated and actual rows, loops,
cost and time, the rest under the database's own names. A figure a database does not give is
absent, and its column with it.

| | Explain Plan | Explain Plan with Run |
|---|---|---|
| SQLite | `EXPLAIN QUERY PLAN` | refused: it has none |
| DuckDB | `EXPLAIN (FORMAT JSON)` | `EXPLAIN (ANALYZE, FORMAT JSON)` |
| PostgreSQL | `EXPLAIN (FORMAT JSON)` | `EXPLAIN (ANALYZE, FORMAT JSON)` |
| MySQL | `EXPLAIN FORMAT=JSON` | `EXPLAIN ANALYZE`, its text read |
| MariaDB | `EXPLAIN FORMAT=JSON` | `ANALYZE FORMAT=JSON` |

The tab stands beside the results' (pinned and closed as they are, the next plan taking the first
one not pinned): whether the statement ran, the database's figures for the whole, then the tree,
or the database's text. A step's details are at the right where the tool is wide, else its
tooltip. An explain is in the log, not in the query history.

**An analyzing explain runs the statement.** The rule, in `plan::check` and `Session::ask`:

- It always runs in a transaction of its own that is rolled back. A statement that reads runs in a
  read-only one, so the database refuses a function in it that writes.
- A statement that writes runs on PostgreSQL and DuckDB, and the tab says "Run, its changes rolled
  back". On MySQL and MariaDB it is refused in words: a MyISAM table would keep the change.
- With a transaction open (manual mode after its first statement, or a `BEGIN`) PostgreSQL uses a
  savepoint, so the user's transaction stays as it was; the others have no such way and refuse
  until it is ended.
- A read-only connection stays read-only. A statement that begins with `EXPLAIN` runs as before.
- What no rollback takes back: a sequence has moved on, and what a function or trigger did outside
  the database stays done.

**The agents' permissions had holes**, found on the way and closed (`weep-mcp`'s `permission`):
`EXPLAIN ("analyze") DELETE ...`, MySQL's and MariaDB's `/*! ... */` comments, which the server
runs, `EXPLAIN ANALYZE EXECUTE ...` and `EXPLAIN PRAGMA ...` passed as reading data. The first two
were seen to write on the real servers.

**Parameters, decided and built.** `weep-db`'s `params` finds them with `script`'s lexer, never in
a string, a quoted name, a comment, a cast, `:=` or an array's slice:

| | Asked for | Sent |
|---|---|---|
| SQLite | `?`, `?1`, `:name`, `@name`, `$name` | bound |
| DuckDB | `?`, `?1`, `$1`, `$name` | bound |
| PostgreSQL | `$1`, `:name` (as `psql` has it) | as literals |
| MySQL, MariaDB | `?`, `:name` | as literals |

PostgreSQL's and MySQL's results are read through their text protocols, which bind nothing, so the
values are written by the grid's own literal writer. A `?` on PostgreSQL is an operator and is
never asked for; `@name` on MySQL is its own variable.

Any run of a statement that has some (Ctrl+Enter, the gutter, the whole file, the history, both
explains) opens a form in the prompt's frame: a row per value, named by its marker with what stands
before it. Empty is NULL, a number is a number, `'5'` in quotes is a text. The form is not modal:
the editor stays in use and the statement keeps its place through edits. What was typed is kept for
each file while WEEP runs, in memory alone; the log, the query history and a tab's title hold the
statement with its markers. The agents' tools ask for none.

**Tested.** `plan` and `params` on captures of the real servers; `tests/common/plans.rs` on SQLite,
DuckDB 2.0.1, PostgreSQL, MariaDB 11.4 and MySQL 8.4: both forms, the data unchanged after an
analyzed write, a writing function refused, an open transaction kept, a read-only connection,
values with quotes, dates, decimals and NULL.

**Seen**, both skins, on SQLite and PostgreSQL: the form (its values kept for the next run), the
tree. In the Fleet skin also folding, the details at the right and as a tooltip, the text, the
menu, an analyzed `DELETE` with its row still there, a click into the editor under the form, a
run with its values absent from the log and the history file; in the tui skin the details at the
right and SQLite's refusal. The plans of DuckDB, MySQL and MariaDB are tested, not seen.

**Left.** No diagram of a plan and nothing that points out its costly steps. The form has no types
and no date picker. A database's own error can quote a value: the log shows it, the history keeps
the error's code alone. On PostgreSQL a `:name` right after a blank in `json_object(k :v)` is taken
for a parameter. Several selected statements have no plan: one at a time.

## The closing pass (2026-12-06)

Seven lanes on one day, each on its own build under `xprobe.py`: PostgreSQL on screen (a
scratch 17.12 with trust auth, four schemas, 2,300 rows, a table of 37 types), DuckDB on screen
(files, memory, a `duckdb:` URL, CSV and Parquet), the password prompt and the keyring
(scram-sha-256 and a scratch Secret Service: a private `dbus-daemon` with `gnome-keyring-daemon`
on it, given to WEEP through `XPROBE_BUS`), the tui skin on SQLite, the quiet test (above), the
completion lanes, and this document. What each fixed is in the code's history; what changed in
behaviour is here.

**Fixed, PostgreSQL.**
- `COPY ... FROM STDIN` and `TO STDOUT` are refused before they are sent (`script::client_copy`,
  tested; the session does not speak the copy protocol). They used to leave the statement
  running and the connection of no use.
- A connection the server ends is found lost by the request that meets it: the worker ends with
  the server's words and the next run connects again. Before, every later statement failed with
  "connection closed", the tool showed the connection open, and the first statement took 5 s.
- After `JOIN` the tables a foreign key ties are offered from every loaded schema, written with
  their schema where it is not a current one; a key naming no schema means its own table's.
- A file is inspected again when it is given a connection, not only at its next edit.

**Fixed, DuckDB.**
- A row that is a URL and names no `driver` takes the driver of the URL's scheme (it was taken
  as SQLite and refused); a written driver is never overruled.
- Every session on one DuckDB file shares one database, opened once a process. A second open
  was a second database on the file, blind to the first and writing beside it (two connections
  naming one file, Test Connection beside an open one). A read-only open beside a writable one
  is refused with words. An `ATTACH` on one such connection is therefore seen by the other.
- A relative path a statement reads (`read_csv`, `read_parquet`, `FROM 'file'`) is looked for
  in the connection file's folder (`file_search_path`), as the connection's own `file` is; it
  was the folder WEEP was started from.
- The catalog is read again after `ATTACH`, `DETACH` and `USE` (`script::reshapes`), and those
  three give no result tab. A `BIT` reads as its digits. An index's columns are read from
  DuckDB's printed list (quoted names unquoted, an expression kept whole). A read-only database
  in memory also opens with `autoinstall_known_extensions` off.
- After a submit the page's count follows the rows added and deleted ("1-4 of 3" before). A
  refused value's words go with its editor on Escape. A half-typed `sales.` is no longer an
  unknown table.

**Fixed, passwords.**
- The keyring's entry is kept with the account it is for (`user@host:port`, the tunnel's host
  after it; `secrets::keyring_account`, tested) and counts for that account alone. Its name is
  the connection's key alone, so another workspace's file giving the key to another host was
  sent the stored password without a prompt.
- The store writes the per-user file alone (`Connections::save_local`). A connect used to
  rewrite the shared file in WEEP's own layout.
- An entry is deleted when its connection is gone from its file or its `savePassword` is no
  longer `forever` (`secrets::forgets`, tested); before, only a refusal deleted one. This is
  the way to have a password forgotten: there is no action for it.
- A refused stored password is deleted before the keyring is asked again (the two raced, and
  the prompt that followed had no check box).
- A `password` key beside `host`, or in the per-user file, is reported like one in a URL and
  never written back. A URL's parse error quotes nothing of the URL. The prompt names a user
  that came from the URL.
- Dialogs with a field, every one: the keys stay in the field after a click beside it (a click
  on the check box sent Enter's empty password), and the focus goes back to the workspace when
  such a dialog closes over no editor (the keyboard was dead until a click).

**Fixed, the tui skin.** The forms are now in `docs/tui-skin.md`, "Databases": the footer's
words on whole cells and in two rows when narrow, `[ Submit ]` as the skin's button, the areas
under the grid behind a rule row, the cell editor's text in its column, the header rule ending
on the last column's line, the result tabs filled and parted by painted lines, and every tui
dialog's buttons in the Fleet skin's order.

**Left.**
- PostgreSQL: a table made from outside WEEP is unknown to the inspections and read-only in the
  grid until Refresh; a table of a schema that is only named is read-only until the schema is
  loaded (WEEP could load it itself); `COPY` through the client is refused, not built
  (`tokio-postgres` has `copy_in` and `copy_out`), and the log cuts the refusal's words; a
  float's infinity reads `inf`; after a submit an added row's computed column shows NULL; a
  pending value in a domain or `oid` column is left-aligned until submitted.
- DuckDB: a relative path in `ATTACH` and `COPY ... TO` is still the folder WEEP was started
  from; one attached database that cannot be read fails the whole catalog read until `DETACH`;
  a `TIMETZ` loses its offset; `COPY ... TO` and `CREATE TABLE AS` come back as a count's row
  logged "1 row fetched"; the unqualified lookup stays wider than DuckDB's (the current schema
  is known only as of the last catalog read, so the narrow rule would speak falsely after a
  `USE`); DuckDB loads extensions installed under the user's `~/.duckdb`.
- The grid and the output: "Export to CSV..." chosen in the Actions list does nothing (the
  grid loses the focus to it; the footer's button works); the console's own total does not
  follow a submit, so a later page shows the old one (read in the code); under a failed submit
  the words and the preview leave the grid a row; the transaction strip shows the active SQL
  file's connection beside another connection's result tab; a log entry's time is the
  statement's end, and "connected", "rolled back" and "committed" name no connection; the
  connection chooser's count includes its "Open Connections File" row; the connection row's
  tooltip says "Connect" once connected, until the pointer moves; a disconnected connection
  with a cached catalog looks like a connected one.
- Passwords: gpui labels every keyring entry `zed-github-account`; the prompt after a refusal
  ticks the check box again; a failing keyring write or delete is silent; two workspaces giving
  one key to two servers overwrite each other's entry (safe, asked at each switch); a password
  the user wrote into the shared file stays there, only reported; a file that does not parse
  shows serde's message, which can quote a value (read in the code); nothing in memory is
  zeroized.
- The tui skin: the three faults at the end of its section in `docs/tui-skin.md`.
- `switchSchema` and `autoSync` are read and written and used by nothing.

## What was seen

What has been looked at in the running app as of 2026-12-06 (step 17's rows 2026-12-22), all under
`tools/fleet-probe/xprobe.py` on Linux (Xvfb, scratch config), PostgreSQL on scratch 17.12
clusters. "Tests" means the library or a plain function is tested and the surface was not looked
at. "Fleet" and "tui" name the skin; the tui skin was looked at on SQLite alone. A file database
takes no password, so the password rows are PostgreSQL's alone.

| Surface | SQLite | DuckDB | PostgreSQL | Notes |
|---|---|---|---|---|
| Connect from the connections file, nothing connecting unasked | Seen, both skins | Seen, Fleet: a relative file, a `duckdb:` URL, memory | Seen, Fleet | |
| Database tool: tree, states, menu, empty state | Seen, both skins | Seen, Fleet: schemas, keys, indexes, checks, views, macros, a sequence, an attached DuckDB file | Seen, Fleet: a schema loaded on its expand, columns, keys, foreign keys, indexes, checks, the routine and sequence groups | No sequence or view row was opened on PostgreSQL |
| Refresh, and the catalog read again after a definition | Not seen | Seen: `CREATE`, `ATTACH`, `DETACH`, `USE` | Seen: `CREATE TABLE`, Refresh after a table made from outside | |
| Loaded schemas kept across a restart | n/a | Not seen | Seen (from the per-user file) | |
| Double click on a table | Not seen | Seen | Seen | `xprobe.py`'s `click double` reaches it |
| Open Connections File and its skeleton | Seen, both skins | Not seen | n/a | |
| Test Connection | Not seen | Seen | Seen, through the prompt | |
| Copy Qualified Name, a changed row's notification | Tests; the toast seen in tui | Tests | Tests | |
| Password prompt: masked, refused and asked again, cancel, asked at each connect without a keyring | n/a | n/a | Seen, Fleet | No password found in either file, the cache, `layout.json`, `session.json` or the log |
| Keyring: found, the check box, written after the server took the password, found at the next connect and after a restart, a stale one deleted, deleted with `savePassword` changed and with the connection removed | n/a | n/a | Seen, Fleet, on a private bus with gnome-keyring | Not seen: a locked keyring, a failing write, `pgpass`, the prompt replaced by another dialog |
| `savePassword`: `untilRestart`, `never` | n/a | n/a | Seen | |
| Idle disconnect and the reconnect, with and without a keyring | Not seen | Not seen | Seen (`autoDisconnectSeconds: 15`) | The keep-alive was not seen |
| A password in a URL, in `properties`, as a key | n/a | n/a | Seen: named in red, never used, never written back | |
| Console: the connection chooser, run icons, the statement at the caret | Seen, both skins | Seen | Seen | |
| Console: an error with its place, notices, the log | Seen, both skins | Seen | Seen: the code and place, a `DO` block's notice and warning | |
| Console: cancel | Not seen | Seen | Seen (`pg_sleep`) | The running mark was not caught in tui |
| Console: a connection the server ended | n/a | n/a | Seen: found lost, the next run connects | |
| Result tabs: the next result in another tab | Seen, both skins | Seen | Seen | |
| Manual transactions: the state, a failed statement, Commit, Roll back | Seen, both skins (the words) | Seen: a failed submit, roll back, commit | Seen: the savepoint a statement, Commit seen from psql only after it | |
| Quit, window close or disconnect with a transaction open | Not seen | Not seen | Seen: each asks | |
| Log: copy, click on an error entry | Not seen | Not seen | Not seen | |
| Kept results: next and last page, the count on a click | Not seen past page 1 | Seen | Seen, through the held cursor (2,300 rows) | |
| Grid: cells, selection, sort, copy | Seen, both skins | Seen: lists, structs, maps, decimals, timestamps, blobs, NULL, unions | Seen: 37 types | |
| Export to CSV | Not seen | Seen (the footer's button) | Seen | Not from the Actions list, which does not reach it |
| CSV file as a table | n/a | n/a | n/a | Seen, both skins, 100,000 rows and 40 columns included |
| Grid editing: a cell, a refused value, delete, add, the marks, the preview, submit | Seen, both skins | Seen: which statements are editable, a submit failed by a foreign key and rolled back whole, in memory too | Seen: a submit refused by the server (23502), one with the row returned, 36 types typed and submitted, a submit with the cursor open | |
| Read-only results and their words | Seen | Seen: no key, a view, a subquery, a join, `* EXCLUDE`, `UNION ALL`, `WITH` | Seen: a join, a computed column, a keyless table, a schema not loaded | |
| Grid editing in manual mode | Not seen | Seen | Seen | |
| The questions: a tab's close, the window's, another page with changes pending | The tab's, both skins | Not seen | Seen, all three | Not seen anywhere: a submit on a closed connection, a quit with changes pending |
| Double click on a cell | Not seen | Not seen | Not seen | Built |
| Completion: select list, `JOIN` with its foreign-key rows, `c.`, a schema's tables | Seen, both skins | Seen | Seen | |
| Inspections | Seen, both skins | Seen, the four | Seen, the four | |
| The tools' visibility, a workspace per trigger | Seen | Seen | n/a | "What makes the tools show" |
| SQL highlighting, folds, outline | Not seen | Not seen | Not seen | Tested in `weep-syntax` |
| Light theme | Not seen | Not seen | Not seen | |
| A second window on one workspace | Not seen | Not seen | Not seen | |
| macOS and its Keychain (2026-12-22) | Seen | Not seen | Seen | `docs/platform-checks.md` |
| Windows (and its keyring) | Not seen | Not seen | Not seen | |
| Step 16: the form's encryption and SSH fields | n/a | n/a | Seen, both skins (2026-12-22): the chips, the CA file, the tunnel's fields, Key file's field; an edited row read back | MySQL's chips (its client's words) tested, not seen |
| Step 16: an encrypted and a tunnelled connection in the explorer | n/a | n/a | Seen, both skins: "PostgreSQL 17.12, TLS 1.3" (`verify-full`, a scratch CA); through a scratch `sshd` the tree read, its note cut by the panel's width. Joined (2026-12-22): "PostgreSQL 17.12, TLS, SSH" with the whole in the tooltip, both skins (the tui skin's cells still cut it at the panel's default width, the tooltip whole) | MySQL 8.4.11 over `verify-full` seen, both skins (joined) |
| Step 16: the unknown SSH host's question, Trust and Connect | n/a | n/a | Seen, Fleet: the fingerprint, the key added to the (scratch) known hosts, the connect went on. Joined: the tui skin's dialog; the passphrase prompt (asked, a wrong one asked again with "SSH did not take it", a right one taken), both skins; a changed host key refused, its words in the row's tooltip, Fleet | The refusal's tooltip runs past the window's edge (one long line) |
| Joined: the form's Test Connection asking the unknown host's question and the passphrase, in the connect's dialogs | n/a | n/a | Seen, Fleet: Trust and Connect from the form, "Connected: PostgreSQL 17.12 (TLS 1.3, SSH bastion)" under the buttons; a wrong passphrase asked again, the right one taken | tui not seen (the same dialogs as Connect's, seen in tui) |
| Joined: an open SQL file keeping the only connection when a second is added | Seen, Fleet: the status item stayed "shop" and a run went to it; a file opened afterwards said "No connection" | n/a | n/a | The second connection was written to the file by hand (the store's reload is the agent's path too); a preview tab replaced by another file is that file closed, so it resolves anew |
| Step 17 (2026-12-22): join cardinality hints | Seen, both skins | Not seen | Seen, both skins (joined: `1 ↔ 0..n`, `0..1 ↔ 0..n` over `verify-full`) | MariaDB and MySQL 8.4 seen, both skins; tested on all five engines, and over TLS and a tunnel |
| Step 17: the MCP server with a client in the app's terminal, its cards (allow, deny, no answer), the import card's statements, the agent's notifications | Seen, both skins | n/a | n/a | A scripted client, not an agent |
| Step 17: MariaDB's tree, runs, grid editing, a refused submit | n/a | n/a | n/a | Seen on MariaDB 11.4, both skins; MySQL 8.4.11's tree and a run seen, both skins (joined), not its grid editing |
| Step 17: an ignored `db/development.sqlite3` showing the tools; the import form's unsaved-changes line; Copy as Markdown and as INSERTs | Seen, both skins | n/a | n/a | |

## Out, and why

- **Any database reached only through JDBC**, and everything JDBC: driver management, the
  driver property table, generic JDBC introspection, the non-SQL stores behind JDBC facades. WEEP
  has no JVM; each database is a Rust driver of its own. ODBC is the open stand-in if generic
  reach is ever wanted.
- **Exact errors and full resolution in every dialect** (DataGrip's 35). That is a parser and a
  resolver per dialect; the database itself says what is wrong when a statement runs (decision
  7).
- **The 13 inspections that need a type system** or flow analysis, the procedural and
  type-level ones. Nothing WEEP runs gives types.
- **Database debuggers** (DataGrip's one is Oracle's PL/SQL debugger): none of the three
  databases has one over an open protocol.
- **The SQL call hierarchy** (registered in DataGrip, off by default).
- **JetBrains' services and formats**: data source templates in the JetBrains Account,
  compatibility with DataGrip's Groovy extractor scripts, the AI and MCP tools.
- **The geo viewer, cloud explorers and the big-data tools** (DataGrip's own; the roadmap's
  table of IDEs lists cloud explorers and big-data tools as out).
- **DataGrip's tree of modal dialogs** (rule 5): connections are a JSON file, made and edited
  by hand or in the connection form, an editor tab (step 12, decision 12), never in a Data
  Sources dialog; WEEP keeps no console of its own and opens none.

## Not taken yet

From the probe's tiers (`00-synthesis.md`), neither built nor out:

- Tier 1: native export and restore (`pg_dump`, `pg_restore`, `sqlite3 .dump`), joins across
  data sources through DuckDB attaching the others, running a tool inside a container.
- Tier 2, "later": modify-table forms and an `ALTER` generator, schema compare, diagrams,
  charts, scripted extractors. (Import from a file was built in the revisit's step 13.)
- From the revisit (DataGrip for VS Code): nothing; SQL Server was dropped by the owner on
  2026-12-22, and the join hints and the agents' history and import tools came with step 17.

## Checked against other clients

2026-12-06: a web search of DataGrip's help for 2026.3, Microsoft's PostgreSQL extension for VS
Code, SQLTools' settings and VS Code's API reference; 22 claims held, 3 did not. The order of the
steps stands, and the tools need no category of their own: DataGrip and VS Code both keep such
tools away by showing them on a condition (Database Output opens on the first run; a view's
`when` clause), which is rule 4. What the check added, and where it went:

- What makes the tools show was not written down. Written down: "What makes the tools show".
- Step 5: the log and the result tabs are one tool, opened by the first run; the result tab is
  used again by the next run and can be pinned (DataGrip's default; a tab per query is a setting
  there). Built (Query Output). The query plan as a third kind of tab: built in step 18.
- Step 5: a result in the panel, as in DataGrip and Microsoft's extension; SQLTools puts it in
  an editor tab beside the file. Built in the panel; an editor tab is left as a later action.
- Step 6: export from the grid, CSV at least. Built (`weep/grid/export-csv`).
- Step 7: show the statements pending changes become before the submit (DataGrip's DML
  preview). Built (`weep/grid/preview`).
- Step 7: what Submit means, to be decided first. Decided 2026-12-06 (decision 8).
- Step 1: SQLTools keeps its connections as JSON too, but ships a form that writes it. Built in
  the revisit's step 12 as an editor tab that writes the file (decision 12); the Database tool
  shows the files' problems.
- Join results became editable in DataGrip only in 2025.2, and a union, a self-join and a
  computed column still are not: step 7's "only where the row's key is known" is the order
  DataGrip took.

## Not found out

- What users call clutter in DataGrip and DBeaver and like in TablePlus or Beekeeper Studio
  (forum threads were read; no claim from them was checked).
- How Zed, DBeaver, DbGate, Harlequin and lazysql do any of this.
- How a client other than DataGrip picks the statement at the caret.
- Which transaction mode the simpler clients default to.
- The probe's own gaps (`00-synthesis.md`, "Still open"; `live.md`, "Not determined"): native
  export, multi-column sort by click, editing nested DuckDB values, DuckDB's explain, plan
  diagrams, an export or import actually run, PostgreSQL's isolation levels.

## Seen on the way, not the pack's

Left for their owners, untouched:

- A JavaScript text whose reparse after random edits differs from a fresh parse
  (`weep-syntax`).
- Ctrl+Space in a `Cargo.toml` going past the crates lane was already mended in `8dd3b2f`;
  since 2026-12-06 typing and the `completion` action ask the lanes through one decision
  (`completion_lane` in `workspace/smart.rs`, tested).
- A file created from outside WEEP shows in neither the file tree nor Goto's file index (seen
  by two passes on 2026-12-06).
- A toast clips a long path at its right edge; "Nothing found" in the Actions popup is cut at
  the bottom; the start page's and the empty pane's tiles are clipped, not centred again, in a
  narrow pane; the completion popup is clipped by a short editor pane; a tooltip stays painted
  under a dialog; a one-line SQL statement gets a fold chevron; in the tui skin the empty right
  panel's title has the frame's line through it.
