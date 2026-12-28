# The HTTP client

Built on 2026-12-24 by `lane/http-client`. This is the record of the HTTP client
(`docs/roadmap.md`, "What the IDEs share, and its form in WEEP": "The HTTP client | None |
Missing"; "Services (L: Docker under Fleet's `docker/*` ids, an HTTP client) goes beside the web
pack"): `.http` and `.rest` files whose requests run on a click, as every JetBrains IDE has it.
Docker is not part of it (`docs/docker.md`). It holds the sources, the decisions, each
step as built, what makes the tool show, the network, the ids, what was seen, what is left and
what is out. Keep it current, in the form of `docs/go.md`.

## Sources

- **Fleet 1.48's own data** (`tools/fleet-probe/out/`, read in the main checkout): **nothing**.
  No plugin of the 88 in `plugins.txt` is an HTTP client; `actions.txt`, `settings.txt`,
  `theme-text-attributes.txt` and `icons.txt` have no entry with `http` or `rest` in it, and
  `documentation.yaml.md` names `http` only inside three URLs of other plugins' prose. So Fleet
  gives no id, key, run.json type, file type name or text-attribute key for this, and every name
  below is WEEP's own, under `weep/` and `weep.` (`docs/weep-ids.md`).
- **The probe of WebStorm**, for behaviour only (`../../jetbrains-probe/webstorm`): the help pages
  `exploring-http-syntax.txt` (the request's parts, comments, names, the short GET form, `###`,
  line continuation of the address, `< file` bodies, multipart, the tags `@no-redirect`,
  `@no-log`, `@no-cookie-jar`, `@no-auto-encoding`, `@timeout`, `@connection-timeout`, the 60
  second defaults, `> {% %}`, `>>` and `>>!`), `http-client-variables.txt` (the kinds of variable
  and their order, the two environment files, files in parent folders, in-place variables, the
  dynamic variables), `http-client-in-product-code-editor.txt`, `http-response-handling-examples.txt`
  and `http-client-cli.txt`; and `reports/02-run-tools.md` (the plugin `restClient` is in all
  eight IDEs; its 28 action ids; "the file format is public; requests via an HTTP crate; JS
  handlers need a JS engine"). No size, colour, word or picture of the IDE is taken: the
  response's words, the selector's rows, the notes and the refusals are WEEP's.
- **The open specification** of the format (JetBrains' `http-request-in-editor-spec`), as
  known, for the grammar: `###` separators, `Method SP Target SP Version`, headers, a blank
  line, the message body, `< path`, `> {% %}` and `> path`, `<> path`, `{{variable}}`.
- **The crates**: `ureq` 3.6.0 (MIT OR Apache-2.0), already the workspace's client for the
  registries and the pack index, with its features `rustls` and `gzip` as the workspace sets
  them; nothing new came into `Cargo.lock` but `weep-http` itself and the grammar crate.

## What the roadmap's rules already decide

- **Rule 1** (Fleet first): Fleet has nothing, so the names are WEEP's. The forms are Fleet's:
  a run icon in the gutter, a run configuration (`run.json`), the run tool's tab, Fleet's
  selector, a status bar item, Settings rows.
- **Rule 2** (common before particular): no new tool. A request is a run configuration of a
  type of WEEP's own, started through the same seams a `package.json` script's or a
  `launchSettings.json` profile's icon uses (`pack::file_places`), run in the run tool.
- **Rule 3** (open data): the format is published; the client is an HTTP library. What needs a
  JavaScript engine (response handler scripts) is out.
- **Rule 4** (quiet): nothing shows or runs until a `.http` or `.rest` file is in the
  workspace; nothing is sent until the user starts a request; the keys that widen what a
  request may reach are read from the user's own settings alone.
- **Rule 5** (Fleet's forms): no dialog. The environment is chosen in Fleet's selector; the
  response is text in a run tab.
- **Rule 8** (packs): the language row is the bundled pack `http`.

## Decisions

1. **A request is a run configuration.** WEEP's own run.json type `weep.http` (`file`,
   `request`, `environmentName`). A request file's run icons each start such a row made in
   memory, never written to run.json; a user may also write one in `.weep/run.json`, where it
   is in the Run & Debug popup, takes `dependsOn` and reruns as any row does.
2. **WEEP itself is the launcher**, as for `weep.cmake`: the row's command is WEEP's own
   program called with `--weep-http`, which reads the request file and its environments,
   sends the request and prints the response. So the response's tab is the run tool's (its
   command line, output, Rerun and Stop), Stop kills the process and with it the connection,
   and no second response view was built. The command line carries the file, the request's
   name or place and the environment's name, never a value.
3. **Nothing is sent that the user did not start.** Opening, editing, highlighting and the run
   icons read text only. There is no "run on open", no preview request, no schema fetch.
4. **A name nothing gives refuses the request.** `{{name}}` with no value is not sent with the
   braces in it (the IDE sends it and offers to define it): the run says which names and how
   to give them.
5. **The order of variables** is the help page's: the chosen environment over the file's
   in-place variables; within the environment files the private one over the public one (the
   page says both ways in two places; the example and the page on environment files have the
   private one win) and a nearer folder's over a farther one's, from the request file's folder
   up to the workspace's root and no further.
6. **The private environment file is only ever read**, and only by the launcher at a start and
   by the selector for its environments' names. Its values are never on a command line, in a
   tab's title, in a notification, in `layout.json` or in a log: what the run says of the
   request is the request line **as written** (`GET {{base}}/users?t={{token}}`), and a
   failure's words, a refusal's and the addresses a redirect passed through go through a mask
   of every private value: plain, percent-encoded in any way (either case of the digits, `+`
   for a blank, encoded again inside another address), in other letter case, in Base64. An
   environment file is read only where its real path, links followed, lies in the workspace,
   and only as a regular file of 1 MiB at most, 4 MiB for all of them together; any other is
   said with the reason. A public file that is a link to a private one is a private one. The
   **response** is shown as the server sent it; a server that echoes a
   header back shows it in the tab (for the owner). Since the second pass the editing help
   reads both files too, off the main thread, for the chosen environment's **names** alone
   (completion, the unresolved-name warning, Go to Declaration); no value is kept in the
   workspace's state, shown in a popup or pointed at: Go to Declaration on a name the private
   file gives opens that file and selects nothing.
7. **A `< file` body only from inside the workspace** (after links are followed) unless the
   user's own `weep.http.filesOutsideWorkspace` is on; the private environment file is never a
   body, whatever the settings say, nor the file its name is a link to; 64 MiB at most, a body of several parts 256 MiB. A
   request's variables may give 16 MiB of text together, and in-place variables may name one
   another 8 deep: past either the request is refused in words.
8. **`{{$env.NAME}}` is off** unless the user's own `weep.http.systemEnvironment` is on: a
   cloned repository's request file would otherwise send a token from this machine's
   environment on one click. With the key on, such a value is masked as a private one is.
9. **No cookie jar, no history, no response file.** WEEP writes nothing about a request:
   `>> file` and `>>! file` are read and passed over with a note, `@no-log` and
   `@no-cookie-jar` are read and change nothing. Each request is one connection with nothing
   kept from the one before. One exception since the second pass, on a click alone: the run
   tab's "Open response" writes the responses the tab already shows to a file in WEEP's
   **cache** (`http-responses/<pid>-<n>/`, the folder 0700 and the file 0600 on Unix), never
   inside the workspace, opens it read-only and deletes it when its tab or window closes or
   WEEP quits. Deleted is only a file this very process wrote, by the exact path it wrote,
   and its folder only when empty: that a path runs through the cache folder decides nothing.
10. **HTTP/1.1, `http` and `https` only.** A request that names `HTTP/2` is sent as HTTP/1.1
    and the run says so; `GRAPHQL`, `WEBSOCKET` and `GRPC` requests and any other scheme are
    refused in words. TLS is rustls with the bundled roots, as the workspace's other clients.
    Second pass: a refused certificate is said in words with what to do; the user's own
    `weep.http.caFile` names a PEM file (`~/` or a whole path; a relative one is refused, since
    a run stands in the workspace) of authorities trusted **beside the system's own**
    (`ureq` cannot join a file with its bundled roots, so with the key set the roots are the
    file's and the system store's through rustls-native-certs); and the check is turned off
    for a request only by `"SSLConfiguration": {"verifyHostCertificate": false}` in the chosen
    environment of **`http-client.private.env.json`**, said in that run's output every time.
    The same block in the public `http-client.env.json` is not read and the run says so: a
    cloned workspace's committed file must not turn the check off. The check is the agent's, so
    with it off a **redirect's** host goes unchecked too: a request to an `http` address that may
    be led to `https` says so before it is sent. Client certificates
    (`clientCertificate`, `clientCertificateKey`) are not sent; the run says so.
11. **Redirects** are followed by WEEP itself (`send.rs`; `ureq` carries every header but
    `Authorization` and `Cookie` to any host), 10 at most, to `http` and `https` addresses,
    unless the request says `@no-redirect` or the user's `weep.http.followRedirects` is off;
    the addresses passed through are listed, masked. On the same origin (scheme, host and
    port) every header stays, `Authorization` too. To another, `Authorization`,
    `Proxy-Authorization`, `Cookie`, a written `Host` and every header holding a value of the
    private file are left out. After 301, 302 and 303 a request with a body goes on as a GET
    without it; a 307 or 308 to a request with a body, or whose method is no question, asks for
    the same again elsewhere and is shown as the answer, not followed.
12. **Time limits** of 60 seconds for the connection and 60 for the answer (the help page's
    defaults), the user's `weep.http.timeout` for both, a request's `@timeout` and
    `@connection-timeout` over them; none longer than a day. A request's redirects share its
    time: the two limits together are the most the whole takes.
13. **The response as text**: the status line, the headers, the body (text by the content
    type's charset; JSON laid out two spaces a level by a formatter of WEEP's own that changes
    only the blanks between tokens, so keys keep their order and numbers their digits; a
    binary body by its size alone; 16 MiB read at most, 200,000 lines of it shown, each cut
    said; JSON that laid out would pass 8 MiB or those lines is shown as received), then the time and the
    size. The charset is any label `encoding_rs` knows (the WHATWG's: `iso-8859-1` is read
    as windows-1252, as browsers do), a byte order mark going over it; no or an unknown label
    is UTF-8.
14. **One environment a workspace**, not one a file, kept by its name in `layout.json`
    (`httpEnvironment`); a row's own `environmentName` goes over it.
15. **The grammar is WEEP's own** (`crates/tree-sitter-http-request`): see step 2 for why
    crates.io's `tree-sitter-http` was not taken.
16. **Address encoding** is the least that makes a URL: blanks, controls, quotes, brackets and
    whatever is not ASCII are percent-encoded, an existing escape and every character with a
    meaning in a URL stay, a fragment is dropped; `@no-auto-encoding` sends the address as
    written. (The IDE encodes more inside query values, `@#$` for one.)
17. **`Authorization: Basic user password`** (two words) is sent as the Base64 of
    `user:password`, as the format has it. The two are told apart as written, before the
    variables are put in, so a password may hold a blank; `Digest user password` is sent as written with a
    note.

### For the owner

- Decision 2: the response in the run tool's tab as plain text, with "Open response" for the
  coloured, foldable document (second pass) on a click. The alternative is the document at
  once, for every run.
- Decision 4: an unresolved variable refuses the request.
- Decision 6, last sentence: the response is not masked.
- Decisions 7 and 8: the two keys and their defaults; and that there is **no key that turns
  the HTTP client itself on**: the click on a request is the user's ask, as a click on a
  `command` row's `curl` is. Rule 4's "nothing goes to the network unless a `weep.` key turns
  it on" is read as being about what WEEP does by itself.
- Decision 9: nothing is written by a run (since the second pass, "Open response" on a click
  keeps its document in WEEP's cache while it is open). A cookie jar and a history would each
  be a file to design.
- Decision 14: one environment a workspace.
- The row's field is `environmentName`, since `environment` is Fleet's field for a row's
  variables.
- The settings rows sit in Settings' "Run and Debug" group, shown only where a request file is.
- The status bar's item takes the place a SQL file's connection has (the last item).

Second pass (2026-12-24):

- **Turning the certificate's check off** (decision 10): built, from the private environment
  file alone, said in the run each time. The alternatives were not building it (a developer
  with a self-signed server then needs `weep.http.caFile` and the certificate as a file) or a
  user's-own settings key for all requests (wider than one environment). The public file's
  block is ignored with a note. A workspace that ships a *private* file in its repository
  (against the format's intent) can therefore turn the check off for an environment the user
  chooses; the run says it in words, and nothing is sent without the user's click. The check
  goes for the whole request, the hosts its redirects lead to with it (`ureq` has one setting
  an agent); `@no-redirect` keeps a request to its own host.
- **`weep.http.caFile`** is a new key, the user's own settings alone (a workspace's
  `.weep/settings.json` cannot name it). With it set the roots are the file's and the system
  store's, not the bundled ones.
- **"Open response" writes a file** (decision 9's exception): in WEEP's cache, on the click,
  gone with its tab, its window or WEEP's quit, and never among the recent files. If WEEP is
  killed with such a tab open the file stays in the cache
  until WEEP's next start, which deletes it (the owner's choice, 2026-12-25). The response
  document is a `.http` file (the grammar reads `HTTP/1.1 200 OK` and its headers as a
  request's lines, the body layer by `Content-Type`), so no new view or language was added;
  its status bar says "HTTP" and it has no run icons.
- **The private file is read for names** by the editing help (decision 6).
- **Presence** (rule 4): an *open* request file now has its run icons and status item whether
  or not the index knows a request file (outside the workspace, git-ignored, made after the
  index was read). The Settings rows and the action in Goto still wait for the index.
- **A request file outside the workspace** runs with its own folder as the root: its
  environment files are that folder's alone, its `< file` bodies that folder's or below.
- **Cancel while connecting**: the crate's caller is answered at once and the worker thread
  is abandoned (below, "Step 5"); `ureq` gives no handle on a connect in progress, and a
  socket of WEEP's own would mean a custom transport with TLS laid over it by hand.

## Steps

| Step | What | State |
|---|---|---|
| 1 | `crates/weep-http`: the parser, environments, the resolved request, the sender, the response as text, the row and the launcher | Built, tested against a local server |
| 2 | The pack `http`, the grammar, highlighting, the JSON body as a layer, folds, symbols | Built, tested |
| 3 | The app: run icons, the row's start, the environment's selector and status item, the settings rows, `run/run-in-context` in a request | Built; seen in both skins |
| 4 | The quiet test | Run (below) |
| 5 | The second pass: TLS tested and its refusals worded, the CA file and the private file's `verifyHostCertificate`, cancel while connecting, charsets, the response as a document, a file outside the workspace or made later, editing help, the file icon and snippets id | Built, tested; seen on Linux, what in which skin under "What was seen" |

### Step 1: `crates/weep-http`

Free of gpui; `serde`, `serde_json`, `ureq`, `base64`, `encoding_rs`, `url`.

- `parse`: a file read line by line, nothing fails. `HttpFile` holds the in-place variables
  (`@name = value`) and the requests; a `Request` its place (from 1), its name (`### name`,
  `# @name name`, `# @name = name`), the request line's chars and row (where the run icon
  stands), the method (none for the short form, which is a GET), the target with its indented
  continuation lines joined, the version, the headers, the body's parts (`Text` with its
  chars; `File` for `< path`, and `<@ path` whose text gets the variables put in), the tags
  and what was read and is not run (`Skipped`: a pre-request script `< {% %}`, a response
  handler `> {% %}` over one line or many, `> file.js`, `>> file`, `>>! file`, `<> file`,
  `import` and `run` lines, a line among the headers that is no header), each with its chars
  and its reason in WEEP's words. A multipart body's lines are joined with CRLF. `Pick` names a
  request by its name or `#3`; `pick_of` gives the name where it is the only one of that name.
- `env`: `http-client.env.json` and `http-client.private.env.json` in the request file's
  folder and each folder above it up to the root. `Variables::get` takes a name or a dotted
  path into an object. A private value is marked and `Debug` never prints it; a file that is
  no JSON object is a problem said by its path and serde's line and column, never its text.
- `resolve`: `resolve(request, source) -> Result<Resolved, Refusal>`. The dynamic variables
  `$uuid`, `$random.uuid`, `$timestamp`, `$isoTimestamp`, `$randomInt`, `$random.integer`,
  `$random.float`, `$random.alphabetic`, `$random.alphanumeric`, `$random.hexadecimal`,
  `$random.email`, `$projectRoot`, and `$env.NAME` behind its key; a target that is a path
  alone takes the `Host` header; `Resolved::mask`.
- `send`: `send(resolved, settings) -> Call`; `Call::poll` gives the `Outcome` once
  (`Response`, `Failed` with masked words, `Cancelled`), `Call::cancel` answers at once. The
  worker thread (named `weep-http`) reads the body in pieces, so a cancel or the size limit
  stops it there; a cancel before that: step 5. The launcher does not need it: its process is
  killed.
- `show`: `shown(response)`, `pretty_json`, the size's and the time's words.
- `rows`, `call`, `launcher`: the run.json type, the launcher's command line (parsed back
  whole, tested), `launcher::main` (answers only to `--weep-http`) and `launcher::run`. Exit
  0 when every request was answered whatever its status, 1 when one was not sent or not
  answered, 2 when the call names nothing to send. A row without `request` runs every request
  of the file in order. `WEEP_HTTP_LAUNCHER` names another launcher (the tests' and probes'
  way; `src/bin/launcher.rs` builds one as `weep-http-launcher`).

Tests as of the first pass (step 5 added to them): 21 in the crate (the parser's chars, half-typed text, CRLF, scripts and tags, picks;
environments' order and that a secret is never printed; resolution, the address, the body
file's guard with a link out of the workspace, `$env`, dynamic values; bodies by type and
charset; JSON laid out; the call's arguments) and 9 in `tests/server.rs` against an HTTP
server on 127.0.0.1 made in the test: a GET as written with its headers and no cookie, a
body with POST, PUT, PATCH, DELETE and GET, the request's own `User-Agent`, redirects
followed, refused by the tag and by the settings, a redirect loop, Latin-1, a binary body, a
418, a body cut at the limit, a server that never answers (the settings' limit, the tag's,
a cancel), a failure that never carries a private value, and the launcher's run with
environment files (the request line as written, the handler's note, the values on the wire,
a body file, the refusals with the server not asked, every request of a file in order, the
program itself). No outside host is asked.

### Step 2: the pack, the grammar, highlighting

- **The grammar is WEEP's own**, `crates/tree-sitter-http-request` (grammar name `http`, MIT,
  a path crate outside the workspace as `crates/tree-sitter-jig`, its generated `parser.c`
  checked in; tree-sitter CLI 0.26.8 from nixpkgs, ABI 15; regenerate in its folder with
  `nix-shell -p tree-sitter nodejs --run 'tree-sitter generate --abi 15 && tree-sitter test'`).
  crates.io has `tree-sitter-http` 0.1.0 (MIT, published 2026-10-12) and it was **not taken**:
  it names no repository, ships no `grammar.js`, node types or queries, has 98 downloads, and
  depends on tree-sitter 0.26 where the workspace has 0.27. The maintained grammar for these
  files (rest-nvim's) is not on crates.io, and a lane takes nothing from the network but
  nixpkgs' packages. No external scanner: a newline is a token, every line-ending rule has a
  twin only the file's end can follow, so a file whose last line is being typed parses with no
  error node. Its nodes: `request_separator` (`separator_name`), `comment` (`tag`: `tag_name`,
  `tag_value`), `variable_declaration` (`variable_name`, `variable_value`), `request`
  (`method`, `target`, `http_version`, `header`: `header_name`, `header_value`; `body`;
  `input_file`, `response_handler` and `pre_request_script` with `script`, `handler_file`,
  `response_redirect`, each with `path`), `variable` (`{{name}}`) in targets, header values,
  variable values and bodies. 16 corpus cases (`test/corpus/requests.txt`).
- **The colours**, the crate's `queries/highlights.scm` on capture names `weep-syntax` already
  maps, so on Fleet's text-attribute keys and no new one: the method `keyword`, the target
  `link`, the version `number`, a header's name `identifier.field`, its value `string`, a
  separator and a comment `comment`, a separator's name `markup.heading`, a tag's name
  `metadata`, a variable's name `identifier.variable`, a dynamic one (`{{$uuid}}`)
  `identifier.this`, the braces and the script marks `punctuation`, `<`, `>`, `>>`, `=`
  `punctuation.operator`. Fleet has no key of its own for any of this; nothing was measured.
- **Layers** (`weep-syntax`'s `http.rs`): a request's body is a layer by its `Content-Type`
  (holding `json`: JSON; `xml` or `html`: HTML; any other type: no layer), and without the
  header by its first character (`{` or `[`: JSON; a tag: HTML). `{{variables}}` and `< file`
  lines stay the request file's nodes and are left out of the layer's text; a body layer's
  syntax errors are never problems. A `{% %}` script's inside is a JavaScript layer (coloured,
  never run), whose syntax errors are said.
- **Folds**: a request over several lines, a script over several lines, and the layers' own.
  **Symbols** (goto/symbol, the Symbols tool): one per request, named by `# @name`, else the
  separator's name, else `METHOD target`. The file's syntax errors are not problems.
- **The pack** `packs/http` ("HTTP Client"): one row, id `http`, name "HTTP", extensions `http`
  and `rest`, the grammar `http`, `# ` comments, the run type `weep.http`; no server, toolchain,
  adapter or formatter. In `table.rs`' `PACKS` and `PARTS` (last), the order tests, the grammar
  list of `weep-pack`'s tests and the Plugins tab's list. The file's icon and the
  snippets' language id came with step 5.

Tests: `crates/weep-syntax/tests/http.rs` (12: the row, a sample's tree, the key of each part,
the JSON and JavaScript layers, a text body with none, the rule without a `Content-Type`, XML
as HTML, layer errors no problems, 17 half-typed texts with no error node, folds, symbols, a
reparse while typing equal to a fresh parse) and the grammar's corpus.

Where the grammar reads otherwise than a user may expect (the parser of `weep-http` agrees on
the first two): a body ends only at `###` or the file's end, so a `#` line, an `@var` line or
a second request line after the blank line is body text; under the request line with no blank
line every line is a header or a comment; methods are upper case only; in a body a line
starting `> ` or `>>` is a handler or a redirect even inside XML text; a Markdown fence marked
`rest` is now painted as a request file (the row's extension), though some mean
reStructuredText by it.

### Step 3: the app

- **Run icons**: `pack::file_places` names a request file's places (`weep_http::rows::places`:
  each request's line with its row), so the common code of `workspace/cargo.rs` puts the
  icons on, follows the edits and reads the text again after each, as for a
  `launchSettings.json`. A click opens the icon's menu ("Run 'name'"), Shift+click runs, as
  every run icon. Never debugged. The row's name, which is the tab's title, is the request's
  name, else the file's name and the request's place (`users.http #3`): never the address.
- **The start**: `weep_run::http` resolves the row to the launcher's call
  (`RunConfig::command`); `workspace/runs.rs`' `config_command` adds the chosen environment
  and the user's keys (`weep_run::http::apply`, `workspace/http.rs`' `http_start`), and the
  unsaved text of every request file the start sends from, its `dependsOn` rows' too, and of
  the environment files they read (step 7), is written first (`http_save_request_files`), since the launcher reads the file; where a save
  fails nothing is sent and a notification says so. **Rerun** goes the same way
  (`runs.rs`' `prepare_run`), so it runs with the environment, the settings and the text as
  they are then. A row that says `#2` keeps what its file's requests were
  (`weep_http::rows::Started`): the rerun looks for the same request, moved or itself edited,
  and says so and sends nothing where it is gone. `main.rs` answers `--weep-http` before anything else starts.
- **`run/run-in-context`** (Ctrl+Shift+R) with the caret anywhere in a request runs that
  request (`http_request_at_caret`), not only on its first line.
- **The environment**: `weep/http/select-environment` opens Fleet's selector ("HTTP
  Environment": "No Environment", then the names from the active request file's environment
  files); the status bar's last item shows the chosen name while a request file is the active
  editor and opens the selector on a click. The choice is the workspace's
  (`layout.json`, `httpEnvironment`).
- **Settings**: five rows (four in the first pass) in "Run and Debug", shown where a request file is
  (`pack::HTTP_KEYS` through the lookups rows' rule).
- **Goto**: the action is offered where a request file is (`pack::LANGUAGE_ACTIONS`).

Tests in `crates/weep`: `workspace/http.rs` (the selector's rows, the status item's words,
the request at a caret); `pack.rs` (a request file's places only where one is in the
workspace; the keys' rows).

### Step 4: the quiet test

Run on Linux, 2026-12-24: `quiet.py --weep <this lane's release>,<f7261460's release>
--displays 240 --jobs 8`, every scene (59 on each build, all exit 0) on the Fleet fixture,
which has no request file, under `strace`.

- **Programs**: the two builds start the same set (`cargo`, `rustc`, `rust-analyzer` and its
  proc-macro server, `git`, `harper-ls`, the terminal scenes' shell and what it runs); none
  is started by one build only. The launcher (`weep --weep-http`) is started in no scene.
- **Threads**: the sender's thread exists only inside the launcher's process, which only a
  started request makes; WEEP's own process gains none.
- **Shots**: 425 on each build, 374 equal to the pixel. Of the 51 others, three are the
  Plugins tab's count of bundled packs (one more: this pack), which is meant. The rest are a
  caret's blink (4 by 44 pixels), the terminal's prompt (the two builds' scratch folders
  have different names) and scenes caught mid-step on a machine under other lanes' load
  (a search field shot before its text arrived, in one build or the other). Those eight
  scenes played again three at a time differed in five other shots, the same kinds, and the
  one large difference had changed sides: timing, not the build.

### Step 5: the second pass (2026-12-24)

**TLS** (`send.rs`, `env.rs`, `launcher.rs`; `tests/tls.rs`). The tests make an authority and
a `localhost` certificate with `openssl` (3.6.5 from `nix-shell -p openssl`; skipped with a
message without it) and serve HTTPS on 127.0.0.1 with rustls. Tested: the certificate trusted
through `weep.http.caFile` (the launcher's `--ca-file`); refused without it in the words "The
server's certificate is signed by no authority WEEP trusts (it is self-signed, or its
authority is a private one)" followed by both ways out; a certificate for another host name,
an unreadable CA file and one with no certificate each in their own words; the private file's
`verifyHostCertificate: false` sends and says so, the public file's does not and says so,
wherever the two files lie (a nearer public one over a farther private one included); only the
JSON value `false` counts, in the block of the chosen environment; `HTTPS://` in capitals is
said as `https://` is; an `http` address with the check off says, before it is sent, that a
redirect to `https` would go unchecked, and says nothing where redirects are not followed. An
expired and a not-yet-valid certificate have words but no test (rustls' error kinds mapped).

**Cancel** (`send.rs`; `tests/server.rs`). `Call::cancel` shuts the agent down
(`ureq::Agent::shutdown`), which breaks a handshake, a sent request's wait and a body's read
at once: tested, the worker thread ends within 2 s of a cancel during a hung answer. **Not on
Windows**: the caller is answered at once there too, but the thread was seen to wait on after
the shutdown (the CI run of 25 December 2026), and ends at the request's time limit (60 s
unless set), which is what the test asks for there. A DNS
lookup or TCP connect in progress cannot be interrupted through `ureq`: there the caller gets
"Cancelled" at once (under 500 ms in the test) and the **worker is abandoned**, its result
dropped; the agent refuses the connection when it does complete, so nothing of the request is
sent (tested with a listener whose backlog is full and which then accepts: no byte arrives).
The thread lives until the connect ends or its time limit. In the app Stop kills the
launcher's process, as before.

**Charsets** (`send.rs`): `encoding_rs`, already in the lock file. Tested with windows-1252,
Shift_JIS, EUC-KR, UTF-16 with a mark, a mark over a wrong label, an unknown label, bad bytes.

**The response as a document** (`show.rs`' `response_document`, `parse.rs`, `weep-syntax`'s
`http.rs`, the grammar's `highlights.scm`; the app's `run_tool.rs`, `pack::run_offer`,
`workspace/http.rs`). A request's run that was answered ends with a row "Open response" in
the link colour (the run tab's fix row, reused: `OutLine::Offer`). The click reads the tab's
own output back into status line, headers, blank line, body (a whole file's run: each
response under `### <name>`), writes it as `<run's name> response.http` in the cache, opens
it read-only and folds each response's headers. The grammar needed no change: the status line
parses as a request's target (painted as a keyword by one more query line), the body is a
layer by `Content-Type` (JSON, HTML, XML and the rest the request files already had), and the
parser drops a "request" whose target is a status line. No file of the response cache gets
run icons whatever a server wrote into its body (`places_of`), and the document's one symbol a
response is its status line, which nothing runs. Its file goes with its last tab in any
window, that window or WEEP's quit (`http_drop_responses`), and it is not among the recent
files.

**Outside and later files** (`pack::requests_file`, `rows::call`). The open file is itself
the file of its language, so the icons need no index. `rows::call` gives a file outside the
root its own folder as root.

**Editing help** (`edit.rs`, `env.rs`' `declared` and `names`; `workspace/http.rs` through the
SQL files' hooks in `workspace/smart.rs`). Completion in the editor's popup: inside `{{` the
chosen environment's names, the file's own `@name`s and the dynamic variables (each row says
which; never a value); a method at a request's first word; header names; values for
`Content-Type`, `Accept`, `Authorization` and a few more. The popup comes by itself after
`{{`, `$` or a name's char, and on `code-completion`. `go-to-declaration` and Ctrl+click on a
`{{name}}`: the environment's value goes over the file's, so the environment file first (the
public one with the name selected; the private one opened, nothing selected), else the `@name`
line, else a notification. A `{{name}}` nothing gives is a warning (source
`weep-http-inspections`), looked for 500 ms after an edit, again when the environment is
chosen, an environment file saved or one changed by another program (step 7); `{{$x}}` WEEP does not know is one too. With no
environment chosen every name the file does not give itself is warned of, in words that say
no environment is chosen.

**Icon and snippets**: `weep/file-http` (WEEP's own outline: an arrow out over an arrow back;
no IDE's drawing), the tui skin's `H`; a request file's snippets go by the id `http`
(`weep_settings::language_id`; WEEP bundles none).

**Several environment files**: already so since step 1 (the request file's folder up to the
root, nearest first; `env.rs`' test). **The corpus' CRLF case**: `.gitattributes` holds
`crates/tree-sitter-http-request/test/corpus/requests.txt -text` and the blob has its CRs
(`tree-sitter test`: 16 of 16).

**Run at the end** (Linux, 2026-12-24): `weep-http` 29 tests, `tests/server.rs` 10,
`tests/tls.rs` 2; `weep-syntax`'s `tests/http.rs` 13; the app's 1063. The Windows cross check
(`tools/windows/cross.sh check --workspace --all-targets`) compiles; nothing ran there.

### Step 6: the review's fixes (2026-12-24)

What a review found, each with a test that fails without its fix (the rules are in the
decisions above):

- A user's own file opened by a path with `..` through `http-responses/` was deleted when its
  tab closed; two windows' first responses had one folder (`workspace/http.rs`: `WRITTEN`,
  `write_response`, `delete_response`).
- A "Redirected from" line, a refused body file's path and a refused scheme printed a private
  value; headers followed a redirect to another host (`resolve.rs`, `send.rs`).
- Environment files were read through links out of the workspace, from devices and pipes,
  without a limit (`env.rs`).
- Steps that grew with the square of the text, or worse: the blank lines round a body, a
  request's name counted for each request, braces nothing closes, JSON nested deep, in-place
  variables that multiply. `parse.rs`' test reads nine shapes of file at two sizes.
- A rerun ran the command of the first start; a failed save sent the old text; a
  `dependsOn` row's file was not saved.
- An enormous `@timeout` overflowed the clock.
- **The run tab** made an element for every line of its output in every frame, whatever the
  run (any type's, in the `fleet` skin): a 16 MiB body of 280,000 lines held the window up
  for 17 s and 3 GB, and each later frame for over a second. Now only the lines in view are
  elements and have their links looked for, in both skins, with each line's wrapping kept
  (`run_tool.rs`' `Wraps`, `in_view`): 0.1 s of the main thread, 340 MB, and nothing worth
  measuring for a page down. A line over 64 KiB has no links.

Seen on Linux through `xprobe.py` in both skins: a rerun after a request was typed before
`#2` (sent as `#3`), after another environment was chosen, with a file changed on disk under
unsaved text (nothing sent, said), a `dependsOn` request's unsaved text sent, a 16 MiB body's
end with the cut said, its document opened, 0600, and gone with its tab, a linked environment
file refused in the selector; a rerun of a request deleted meanwhile (nothing sent, said) and
a user's file opened through the cache folder left alone, where the build before sent another
request and deleted the file.

### Step 8: a review's fixes (2026-12-27)

Found by a review before the release, each with a test that fails without its fix except
where it says so:

- **A multipart file upload was malformed**: the blank line over a `< file` line was dropped,
  so the part's headers never ended, and the parts were joined by a bare LF. A body's blank
  lines are now dropped at the whole body's two ends alone, one between text and a file is
  sent (in a plain body too), and a multipart body's parts are joined by CRLF. The example of
  WebStorm's help has two things beside the message, read so in a multipart body alone: a
  `//` line straight under a part's headers and blank line is a comment, and blank lines
  between a `< file` and the next boundary are not the file's. A text part whose content is
  to begin with `//` can only be sent from a file. `tests/multipart.rs` reads the bytes with
  a strict parser of its own.
- `Basic {{user}} {{password}}` with a blank in the password was sent as it was, not encoded
  (decision 17).
- A body file that `http-client.private.env.json` is a link to was sent (decision 7).
- POST, PUT and PATCH without a body went as an empty chunked body; they say
  `Content-Length: 0`.
- A launcher that got no thread waited without an end; it says so and exits 1.
- **A response document in two windows** (its tab moved or copied into a new window) lost its
  file with the first window's tab; it goes with the last tab of any window. Seen, no test of
  its own.
- `tabs/reopen-closed-tab` after a response's tab said "Cannot read file"; it passes over it.
- The start's sweep did nothing now and then (its test failed in 2 of 120 full runs, ten at
  once): `.making` was unlocked by closing it alone, and a process another thread starts at that
  moment holds a copy of the locked file until its `exec`. It is unlocked in so many words
  (`Making`); none of 640 such runs failed after that.

Seen on a virtual display, in the build before and the one after: the response's tab moved
into a new window (struck through and its file gone before; whole after, and the file gone
with that tab), copied (closed there, the file stays; WEEP quit with both open, it is gone),
and closed and `Reopen Closed Tab` (fleet and tui). The multipart example went from the launcher to
a server on 127.0.0.1 whose parser is werkzeug's: two files and a field, each as written. The
launcher under `prlimit --nproc=1` said "The request's thread ended or could not start" and
exited 1. **Not tried**: Windows and macOS.

## What makes the tool show

| Thing | Shows or runs when |
|---|---|
| The colours, folds and symbols of a request file; the status bar's "HTTP" | A `.http` or `.rest` file opened |
| The run icons on its requests | A `.http` or `.rest` file opened, wherever it lies; read from its text, nothing started |
| Completion, the unresolved-name warnings, Go to Declaration | A request file opened; the environment files read for names when the popup is asked for, 500 ms after an edit, on the jump; with an environment chosen, a `stat` of them each second |
| The run tab's "Open response" row | A request's run ended with a response; the file written only on the click |
| The status bar's environment item | A request file is the active editor |
| `weep/http/select-environment` in Goto; the five Settings rows | A `.http` or `.rest` file in the workspace |
| The environment files read | The selector opened (names only), or a request started (by the launcher) |
| A request sent | Only on the user's start: the icon's menu or Shift+click, `run/run-in-context`, Rerun in its tab, a `weep.http` row started from the Run & Debug popup or as another row's `dependsOn` |
| The launcher's process | From such a start to the response's end; one thread more inside it while the request is on its way |

No thread, timer or process is added to a WEEP in which no request was started.

## The network

| What goes out | When | WEEP's guard |
|---|---|---|
| The request as written, to the host it names | The user's start of that request | Nothing before the start; an unresolved name, `$env` without its key, a body file outside the workspace or the private file as a body refuse it; `http` and `https` only |
| Requests to the addresses a 3xx answer names | While following that request's redirects | 10 at most; to another origin no `Authorization`, `Proxy-Authorization`, `Cookie`, written `Host` or header with a private value (decision 11); `@no-redirect` or `weep.http.followRedirects` |
| A DNS lookup of the request's host | With the request | None beyond the above |
| A proxy | `ureq` reads the usual proxy variables of the process's environment | The user's own environment |
| Cookies | Never: none kept, none sent but a `Cookie` header the request writes itself | No jar |
| A request without the certificate's check | Only with `"verifyHostCertificate": false` in the chosen environment of the private file | Said in the run; the public file's is not read; no settings key |
| The private environment file's values | Only inside the request the user started, where the request file puts them | Never elsewhere (decision 6) |

The keys `weep.http.filesOutsideWorkspace`, `weep.http.systemEnvironment` and
`weep.http.caFile` are read from the user's own settings (`AppSettings.settings`), never with a workspace's `.weep/settings.json`
over them. A workspace's run.json row of type `weep.http` runs, as every row, only on the
user's start, and can name none of them: the launcher's flags for them come from the app.

## Ids

In `docs/weep-ids.md`, "The HTTP client". All WEEP's own: the action
`weep/http/select-environment`; the settings `weep.http.followRedirects`, `weep.http.timeout`,
`weep.http.filesOutsideWorkspace`, `weep.http.systemEnvironment`, `weep.http.caFile`; the
launcher's `--ca-file`; the icon `weep/file-http`; the diagnostics' source
`weep-http-inspections`; the cache folder `http-responses/`; the run.json type
`weep.http` with `file`, `request`, `environmentName`; the launcher's flag `--weep-http`; the
variable `WEEP_HTTP_LAUNCHER`; `layout.json`'s `httpEnvironment`; the pack id `http`, the row
id `http` (VS Code's for these files) and the grammar name `http`. The file names
`http-client.env.json` and `http-client.private.env.json` are the format's.

## What was seen

Linux, 2026-12-24, through `xprobe.py` (2560x1600 at scale 2) on a
fixture workspace (`api/users.http` with four requests, the two environment
files) against a local server on 127.0.0.1 (Python 3.13's `http.server`), in
the `fleet` skin and the `tui` skin:

- The file's highlighting: the separators' names, the methods, the URLs, the
  header names and values, `{{variables}}` (a `$` one apart), the `# @tags`,
  the JSON body as JSON and the handler script as JavaScript.
- A run icon on each request's line (four), in the gutter in `fleet` and
  before the line number in `tui`. Its menu holds "Run 'List the users'" with
  the run action's key and the common hint line; there is no Debug row.
- The status bar's item: "No Environment" at first, its tooltip, and after
  the selector ("HTTP Environment", "No Environment" above the line, `dev`
  and `staging` below) `dev`. The choice is in `layout.json` as
  `httpEnvironment` and is still there after the next save of the layout
  (the first probe found it dropped; `entry_json` keeps it now).
- Shift+click on an icon and `run/run-in-context` with the caret in a
  request: a run tab named after the request (`List the users`, `create`,
  `users.http #3`), the line `http api/users.http create --environment dev`,
  the request line as written, the notes (the handler script on line 18 is
  not run), the status line, the headers, the JSON body laid out, the time
  and the size.
- `# @no-redirect` on `/old`: `302 Found` with its `location`, not followed.
- `{{missing}}`: "Not sent: no value for {{missing}}. ..." and exit 1, the
  tab marked failed in both skins; nothing reached the server.
- The private file's token is in no tab title, no command line, no
  `layout.json`, no log: `grep -r` for it over the probe's whole scratch
  folder finds nothing.
- Settings, searched for "HTTP": the four rows of the first pass under Run and Debug. Plugins:
  the bundled "HTTP Client" row and its page.
- A workspace with no request file (a `main.rs` and a README): no status
  item, and Settings searched for "HTTP" says "No settings found".

Found by looking and fixed: a file named on the command line opened before
the index knew its language was here, so it had no icons until reopened
(`places_indexed` gives such documents their places when the index is read);
and the chosen environment was dropped by the layout's next save.

The second pass, Linux, 2026-12-24, the same way, against `http.server` and the same behind
TLS with a certificate of a made authority, both on 127.0.0.1.

In the `fleet` skin and the `tui` skin:

- The file's icon (`H` in `tui`) in the Files tool and on the tab; the unresolved names'
  warnings, with an environment chosen and (`fleet` only) with none.
- The popup after `{{`: names and where each comes from, no value.
- "Open response" under the output, and its document: headers folded, the JSON body coloured
  (`fleet`), an HTML body coloured (`tui`), the crumb `HTTP/1.0 200 OK`.
- The environment whose private block has `verifyHostCertificate: false`: sent, with the line
  that says the certificate is not checked.

In `fleet` alone:

- The same request with no such block: refused in words, though the workspace's own
  `.weep/settings.json` named the right authority in `weep.http.caFile` (that key is not read
  there). With the block in the **public** file: refused, and the run says it is not read.
- An `http` address that leads to `https` with the check off: the note before the request.
- A body with a `###` and a `GET` line in it: no run icon in its document.
- Header names in the popup; Ctrl+click on a name of the private file (opened, nothing
  selected) and on one of the public file (the name selected).
- A request file outside the workspace: its icon, its run, its response. One made after the
  workspace was opened: its icon.
- The five Settings rows.
- The response's file (0600, its folder 0700) gone when its tab closed, and when WEEP quit with
  the tab open; `layout.json` does not name it.

In `tui` alone: the authority named in the user's own `weep.http.caFile`: answered, with no
line about the check.

The private token was looked for in the probes' whole scratch profiles (`grep -r`) and found
nowhere.

Found by looking and fixed: an `http` request led to an unchecked `https` host with nothing
said; a server's body could put run icons in its own document; the response's file outlived a
quit and stood among the recent files; the crumb read `HTTP/1.0200OK`.

Not seen: macOS and Windows (neither was run); an XML response's document; a second window
closed while WEEP goes on (the same call as the quit's); a cancel's effect in the app. No
request was made to an outside host (the lane's rule allows no network use), so the bundled
roots and the system store's were not seen to accept a public server. The quiet test (step 4)
was not run again for the second pass.

### Step 7: three leftovers (2026-12-25)

- **Unsaved environment files** are written before a start as the request files are: those of
  the folders from the request file up to the root (`env::places`), public and private, when the
  start names an environment (without one the launcher reads no value of theirs). Where a save
  fails nothing is sent; the notification has the file's name and nothing of its text.
- **An environment file another program changes** (or makes, or deletes) has the warnings and
  the status bar's item looked at again: a `stat` of those same places on the workspace's disk
  poll (1 s), off the main thread, one look at a time, only while a request file is open and an
  environment chosen (`http_watch_environments`). The item of a chosen environment that no file
  of the request file has is in the error colour and its tooltip says so.
- **A name taken from the popup** before a `}}` leaves the caret after it: the braces, and the
  rest of a name between, are part of what is replaced (`edit::complete`).

Tests: `env.rs` (the places), `edit.rs` (the caret after the braces, another name's braces left
alone), `workspace/http.rs` (the files a start writes, a changed stamp, the item's words).

Seen on Linux through `xprobe.py` in the `fleet` skin, a build of the commit before beside this
one, against a server on 127.0.0.1: a value typed and not saved is what the server got (the old
build sent the disk's); a save refused by the file system sent nothing and said so (the old build
sent the old value); `dev` taken out of the public file by another program warned of `{{who}}`
within three seconds and put back took the warning away, with no key pressed (the old build saw
neither); `dev` gone from both files made the item red, with its tooltip; `w` and Enter between
`{{` and `}}` left the caret after the braces. Not seen: the `tui` skin, macOS, Windows, and a
private file with unsaved text (tested by its path only).

## Left

- A cancel while the name is looked up or the TCP connect is on its way leaves a thread
  until that ends (step 5); nothing is sent. On Windows a cancel during the wait for the
  answer leaves one until the time limit.
- The response document is made from the run tab's text: a body the tab cut at its limit is
  cut in the document, a binary body is its size line, JSON is as the tab laid it out. No
  saving of a response, no diff of two.
- `http-responses/` is swept at WEEP's start, before a window opens (`sweep_responses`, the
  owner's choice, 2026-12-25). Each document's folder holds a file `.in-use` its WEEP keeps
  locked, so what another running WEEP shows stays and what a killed one left goes. A folder with
  no such file (a WEEP from before) goes once it is a day old. Only WEEP's own files are deleted;
  on a disk without file locks nothing is.
- A request edited together with others around it, so that nothing tells which it was, counts as
  gone for a rerun.
- One environment for the workspace, not one per file.
- A request file outside the workspace reads environment files from its own folder alone.
- The Settings rows and the action in Goto come when the index is next read after a first
  request file is made.
- Completion knows no header's values beyond a short list, no URL's parts, nothing of the
  environment file's own JSON; no rename of a variable, no usages.
- An expired or not-yet-valid certificate's words are untested; client certificates are not
  sent.
- WEEP bundles no snippets for request files; the user's go by the id `http`.
- `multipart/form-data` is sent as written (the file's own boundary lines), but for the two
  things the format's own form holds beside the message (step 8). The grammar does not know
  them: such a `//` line is coloured as body text.
- A Markdown fence named `http` or `rest` is highlighted by this grammar now.
- The handler script's layer is JavaScript without the client's globals:
  nothing is said of them, and nothing is run.
- macOS and Windows: not run (`docs/platform-checks.md`, "The HTTP client").
- The other Services rows are not part of this (Docker: `docs/docker.md`).

## Out, and why

- **Response handler and pre-request scripts** (`> {% %}`, `> file.js`, `< {% %}`): they are
  JavaScript against the IDE's `client`, `request` and `response` objects (rule 3: WEEP has no
  JavaScript engine, and running a workspace's script on a response is code execution a click
  on "run a request" does not ask for). They are read, coloured and passed over with a note.
  With them go global variables (`client.global.set`), tests (`client.test`), per-request
  variables set by a script, and `request.iteration()`.
- **A response written to a file** (`>>`, `>>!`) and **references to kept responses** (`<>`):
  WEEP writes nothing about a request (decision 9).
- **A cookie jar and the request history** (decision 9).
- **`import` and `run`** of another file's requests.
- **GraphQL, WebSocket and gRPC requests, HTTP/2 and HTTP/3**: other protocols or a client
  `ureq` is not.
- **OAuth 2 and the other `Security` blocks of an environment file** (`$auth`), Digest and
  NTLM authentication worked out, client certificates and the rest of the `SSLConfiguration`
  block (`verifyHostCertificate` alone is read, from the private file: decision 10).
- **Conversion** from and to cURL and Postman, the OpenAPI and endpoint tools, "Generate
  request", live templates.
- **The command line client** (`ijhttp`): WEEP's launcher is not a tool for scripts.
- **The Services tree**: responses live in run tabs.
- **Docker** (not this lane's: `docs/docker.md`).
