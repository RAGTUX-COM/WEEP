# YAML

Built on 2026-12-27 on the lane `yaml`: the bundled pack `packs/yaml`, at rung 0 (text) and
rung 1 (a server) of `docs/roadmap.md`'s ladder. This is the record: the sources, the decisions,
what was built, tested and seen, what is left and the points for the owner.

## Sources

- **Fleet 1.48**, run on `xprobe.py` display 670 with Smart Mode off: the colours, the folds, the
  Symbols, Enter (`docs/fleet-probe.md`, "YAML: the colours of a file"). Fleet has six keys of
  its own for YAML in its themes, no settings key but the feature flag
  `ff.yamlEnableDeindentingEnterHandlers`, no action and no server.
- **The grammar**: tree-sitter-yaml 0.7.2 (tree-sitter-grammars, MIT), from crates.io.
- **The server**: Red Hat's yaml-language-server 1.23.0, driven by a script in a network
  namespace without a network, and read.
- **File types**: VS Code's `yaml` extension; the documentation of the tools named below.

## Decisions

1. **A pack of its own**, `yaml`, after `http` in `PACKS` and `PARTS`: YAML files sit in projects
   of every language.
2. **Files**: VS Code's extensions `.yaml .yml .eyaml .eyml .cff .winget` (not its TextMate
   ones), and by name `.clang-format _clang-format .clang-tidy .clangd .yamllint .gemrc
   pixi.lock`. A name that may be JSON as well (`.prettierrc`, `.eslintrc`) is left alone. The
   id is VS Code's `yaml`, the name Fleet's "Yaml".
3. **The published crate, not a vendored copy**: 188 KB compiled with its external scanner, which
   is C11 and whose build script handles MSVC (read, not built there).
4. **Fleet's colours as seen**, odd ones too: a plain value has one colour whether it is a number,
   a boolean or a word, only a double-quoted one is a string, a literal block (`|`) is the text's
   colour and a folded one (`>`) a value's.
5. **The grammar's errors are problems.** Of 5,524 files of other
   projects (GitHub's starter workflows, Kubernetes' examples, kube-prometheus, bitnami's charts,
   Ansible's examples, the crates in cargo's registry) 2,957 are Helm templates; of the other 2,567
   it has an error in four, all of them broken: three that libyaml refuses too and one whose
   indentation is wrong. On the YAML test suite's cases it
   has an error in 1 of 312 valid ones and in 90 of 94 invalid ones. A Helm template (`{{ … }}`
   outside a string) is no YAML and says none: told by two `{` side by side in the tree, which
   was right for all 2,957 of bitnami's charts. Jinja's `{% … %}` is still an error.
6. **Symbols** are Fleet's: every key, a mapping `{}`, a list `[ ]`, the rest `p`, a list's
   scalars by their text and its mappings' keys directly under it. Goto's symbol search takes
   the keys three deep outside lists, JSON's rule.
7. **Folds**: each pair and each `---` document as in Fleet, and a list's item from its `- ` row,
   where Fleet has an odd one on the item's second row. A `---` is not a sticky line.
8. **Enter** is Fleet's in a list (under the key after `- key: value`, a new `- ` after `- value`)
   and goes a level in after `key:` and after `|` or `>`, where Fleet stays: what the task asked,
   and VS Code's and the IDEs' way. Two spaces where the file and `.editorconfig` say nothing,
   and never a tab, whatever a setting says. Enter reads one line, so a `- x` in a script inside
   a block scalar goes on with `- ` too.
9. **The server is optional and starts when a YAML file is opened**, as the JSON server does. A
   workspace with only `.github/workflows/ci.yml` starts nothing until that file is opened. A
   missing server is an information, once on this machine, with an install on a click through npm
   into WEEP's folder. So a repository's one workflow file does not nag.
10. **Nothing is fetched unasked.** The server's `schemaStore.enable` is off, and
    `yaml/registerContentRequest` after the handshake makes it ask WEEP for each `http:` and
    `https:` schema, answered as the JSON server's (`weep_lsp::schemas`). The one key for both
    is the user's own `weep.json.schemaDownload.enable`. With it on, SchemaStore's catalogue is
    on too, and **that one file the server fetches itself**, at its start, not through WEEP;
    `weep.yaml.schemaStore.enable: false` keeps it off. A workspace's settings turn none of it on.
11. **A schema line reads the workspace alone.** The server reads
    `# yaml-language-server: $schema=/etc/passwd` itself and quotes the file in its error, and
    has no setting against it. WEEP starts it with a guard (`weep_toolchain::node::confined`, the
    environment `node.confined`): Node.js runs a few lines first that let `fs.promises.readFile`
    read only the workspace, the server's own package and the files the user's own
    `weep.yaml.schemas` names. The path is compared as written, then with its links resolved.
    It stays on with downloads on. The guard closes that one door; it is no sandbox. It needs
    Node.js 18.18 or later: an older one refuses the option and the server does not start.
12. **Its words for a refused schema** ("No content."; since 1.25.0 WEEP's own reason for an
    address) are replaced by WEEP's reason, as a warning.
13. **Prettier and the server never both format**: the Prettier row takes the place of the server's
    formatter where it applies (`reformats`), and its default files, Fleet's, hold no YAML, so
    by default the server formats (with a Prettier of its own inside).
14. **The Compose files are left** to the docker pack; see the next section.
15. **Markdown**: a fence named `yaml` or `yml` and the front matter are painted as YAML. Fleet
    paints neither.
16. **A workspace below a dot-folder** (`~/.config/app`): since 1.25.0 the server's `**` enters no
    folder whose name starts with a dot, and it matches against the whole path, so no pattern of
    `weep.yaml.schemas` matched there. WEEP sends each pattern a second time with those folders
    named (`schemas::name_dot_folders`). SchemaStore's own patterns, which the server fetches
    itself, are not helped.

## Another pack's YAML files

The Docker pack's Compose files are such a row (`packs/docker/languages.toml`), joined on
2026-12-27: with `yaml` disabled the Docker pack is refused.

A row with `grammar = "yaml"` gets the colours, symbols, folds, Enter and indentation, which ask
for the grammar and never for the row; `servers = ["yaml"]` gets the server, which takes the
language id `dockercompose` as well. A row that names a file whole comes before one that has its
extension, so nothing here has to change:

```toml
[[language]]
id = "dockercompose"
name = "Compose"
file_names = ["compose.yaml", "compose.yml"]
grammar = "yaml"
line_comment = "# "
servers = ["yaml"]
```

`another_packs_row_takes_the_yaml_grammar_and_server` (`weep-pack`) holds it. A bundled pack that
does so stands after `yaml` in `PACKS` and `PARTS`, and is refused with the reason when `yaml` is
disabled, as `web-frameworks` is without `web`; the tests in `crates/weep-pack/src/tests.rs`
that disable each bundled pack in turn name that case. The file icon and the tui letter go by the
row's id (the icon by `.yaml` and `.yml` too). Without such a row a Compose file is YAML.

## What was built

| Where | What |
| --- | --- |
| `packs/yaml` | the pack's two files |
| `weep-syntax` | `yaml.rs` (colours, symbols, folds, Enter, templates), `Language::Yaml`, the Markdown injections, `indent::Step::Under`, `own_width` and `never_tabs` |
| `weep-text` | `LineStep::Under`: a column past the line's indentation, and text written there |
| `weep-lang` | `Server::after_initialized`, notifications sent after the handshake |
| `weep-toolchain` | `node/confined.rs` |
| `weep-lsp` | `servers.rs` (`trusted`, `USER_ONLY`, the user's schema files), `schemas::say_refusals`, the server's schema lens left out (its click is a command of VS Code's) |
| themes | Fleet's `identifier.anchor.yaml`, `identifier.alias.yaml`, `punctuation.operator.merge.yaml`, `schema.yaml` |

`Outline::new` (the Symbols tool) counted a row's namesakes among all its siblings, so 17,500 keys
under one list took half a second a key typed. It keeps a count now; every language gains.

## Tests

- `crates/weep-syntax/tests/yaml.rs`: every colour measured, symbols, folds, Enter, problems and
  templates, Markdown. Two run by hand: `corpus` (`WEEP_YAML_CORPUS`), `the_time_a_large_file_takes`.
- `tests/trees.rs`: random edits reparsed and highlighted against a fresh parse and
  tree-sitter-highlight.
- `crates/weep-lsp/src/yaml.rs`, against the real server, skipped without it: problems, hover,
  completion, symbols, an alias's definition, rename of an anchor with its aliases, formatting;
  no request without a schema line; an address asked of WEEP and refused; `../`, absolute,
  `file:`, `/etc/hosts` and a link out of the workspace all unread; the user's own schema read.
  Run once under `strace`: the server made no internet socket.
- `node/confined.rs` runs the guard on the machine's Node.js.

A file of 22,500 lines, release build: parse 90 ms, all its colours 54 ms, 60 lines'
6 ms, folds 15 ms, symbols 22 ms (about twice that when the machine is busy). A letter typed at the
end parses in 2 ms, in the middle in 40 ms (off the main thread): the scanner's state after it is not reused.

## Seen on screen

Linux, displays 671 to 674, dark theme: a workflow, a manifest of three documents with its folds
and its Symbols, a file with anchors, tags and both kinds of block, a Markdown file with front
matter, the refused schemas, Enter typed through a list, the 22,500 lines at their end (sticky
lines, the server's "Unused anchor" marks). Typing there cost the main thread 140 ms a key, a JSON file
as long 170 ms before `Outline::new` was changed, on a machine busy with other builds. The anchors' file in the tui skin.

## Left

- macOS: nothing was run there. Windows: the server's tests and the two cases of decisions 12 and
  16 in the app (2026-12-28).
- Shell inside a workflow's `run: |`, and GitHub's `${{ }}`, have no colours of their own.
- The schema of a file is not shown or chosen anywhere.
- A tag the server does not know (`!vault`, `!Ref`) is an error until `weep.yaml.customTags` lists it.
- The Markdown preview shows front matter as a heading, as before.
- The JSON server reads a `$schema` outside the workspace as well; it does not quote the file. The
  same environment could be named in its row.

## For the owner

1. **Enter after `key:`** goes a level in; Fleet stays at the key's column.
2. **One key for both languages' schemas**, `weep.json.schemaDownload.enable`, whose name says JSON.
3. **SchemaStore's catalogue** comes with that key, fetched by the server itself.
4. **Prettier on YAML**: only where the user adds it to Prettier's files.
5. **A template's silence**: a file with one `{{` outside a string says no syntax error at all.
