# Helix mode

The Helix editor's modal, selection-first editing in WEEP's editors, built at the owner's ask
(2026-12-24) in the shape vim mode has: an engine without gpui (`crates/weep-helix`), and the
app side carried by vim mode's own files. Off by default (`weep.helix.enabled`). A deliberate
departure: Fleet has no Helix mode, so every id and key here is WEEP's own
(`docs/weep-ids.md`, "Helix mode").

## Sources

- **Helix's documentation** (helix-editor/helix `book/src`: `keymap.md`, `usage.md`,
  `textobjects.md`, `surround.md`, `commands.md`, `remapping.md`, `editor.md`), fetched
  2026-12-24. It gives the keys, the commands' names and one-line descriptions (which the key
  hints show), the config's form.
- **The real editor**, `hx` 25.07.1 from `nix-shell -p helix`, as the oracle: run headless in
  a PTY (`script`), a scratch HOME and XDG folders, `hx -c <a config with auto-info off>`, the
  keys piped in, `:w!`, and the file read. An Escape needs a pause after it, or the next key
  reads as an Alt chord.
- **None of Helix's code.** Helix is MPL-2.0: the behaviour was taken, and no code, test,
  theme or runtime query of it is in WEEP. The command names and their descriptions are
  Helix's, as a `config.toml` must name them.

## Decisions

1. **One path for both modal modes.** `weep-helix` depends on `weep-vim` and speaks its
   `Key`, `Effect`, `Outcome`, `Viewport`, `CaretShape` and `CommandLineView`. So the app's
   interceptor, its effects (`:w`, `:q`, splits, focus, tabs, actions by id), the status bar's
   pill, pending keys, prompt and messages, the caret shapes and the scrolls are vim mode's own
   code, fed by either engine. The view's state (`editor/vim.rs`' `VimState`) holds a
   `HelixView` in the `VimView`'s place. Vim mode's behaviour is untouched: its tests are
   green and with `weep.helix.enabled` off no line of Helix mode runs.
2. **What the engines share, and what not.** Shared from weep-vim: those types, and the plain
   helpers that are the same in both editors (`motion::scan_unmatched` for brackets,
   `number_at`/`add_to_number` for Ctrl+A, the argument text object). Not shared: registers
   (Helix's hold a value per selection), the word motions (Helix's select what they pass), the
   word and pair objects (they differ at the edges; the oracle said so), search (Helix's
   regex is Rust's, which is weep-text's own: no translation of Vim's pattern syntax).
3. **Selections are the engine's own.** weep-text's `Cursor` merges selections that touch;
   Helix keeps them apart (only overlapping ones merge). The view keeps its ranges (anchor and
   head as gaps, a cursor one char wide) and writes them to the `Cursor` after each key for
   drawing and for the app. A selection the app made meanwhile (a click, a drag, its own undo)
   is taken as the view's (`Helix::observe`).
4. **Insert mode is the editor's own typing.** In insert mode the `Cursor`'s carets are the
   truth, so the IME, dead keys, auto-pairs, the indenter and completion work as without the
   mode; the engine follows each selection's other end through the buffer's edit log and
   makes the insert one undo step on Escape.
5. **One modal mode at a time; Helix mode wins.** With `vimEmulationEnabled` and
   `weep.helix.enabled` both on, Helix mode acts (`weep_settings::helix::modal`, a tested
   plain function): it is the one WEEP's own key asked for, where Fleet's key may come along
   unasked in a Fleet settings file. A notification says so once a run. *Confirmed by the owner,
   2026-12-24.*
6. **Carets**: block in normal mode, bar in insert, underline in select, as asked. Helix's
   own default is a block in all three; its documentation's example config has these three.
   `[editor.cursor-shape]` and `:set cursor-shape.insert block` change them. *Confirmed by the owner,
   2026-12-24.*
7. **Ctrl chords**: by vim mode's rule, a list (`weep.helix.ctrlKeys`), default
   `dufboiaxwr`. Ctrl+C and Ctrl+S stay WEEP's copy and save (Helix's comment toggle is also
   Space `c`; its jumplist save has no other key). A listed chord is taken only where the
   engine binds it, and every Ctrl chord while a prompt is open. Since the second pass a chord
   that goes on with the keys pending (Ctrl+W Ctrl+S, Space `G` Ctrl+C) is the engine's too,
   listed or not. **Alt chords** need no list:
   one goes to the engine where its keymap binds it (`Alt-s`, `Alt-;`, `Alt-C`...), else on to
   WEEP's keymap; an Alt chord with Shift is on Linux the char the layout makes of it, on
   macOS and Windows read by the US layout (`Alt-:` is Alt+Shift+`;`). *Confirmed by the owner,
   2026-12-24.*
8. **The IDE's keys are WEEP's actions** by their Fleet ids (below, "Space mode"), not
   pickers of Helix's own: WEEP's Goto panel, tools and popups take over from there with their
   own keys.
9. **The config is read, never written.** `weep.helix.configFile`, else `helix.toml` in
   WEEP's config folder (with its `[editor]` options), else Helix's own `config.toml` for its
   `[keys]` tables alone: a Helix user's remappings come along, their Helix options
   (`mouse`, `bufferline`, a theme) do not reach into WEEP.

## What is in

Helix's keymap page, section by section. "Built" is checked against `hx` where an edit can
show it (`tests/real_hx.rs`, some 380 cases and 19 on a file with changes against git) or by the
tables (`tests/table.rs`, `tests/app.rs`). The table is as of the second pass (2026-12-24;
"The second pass" below says what it added).

| Section | Built | Not built |
|---|---|---|
| Movement | `h j k l` and the arrows, `w b e W B E`, `t f T F` (across lines), `G`, `Alt-.`, Home, End, Ctrl+B/F, Page Up/Down, Ctrl+U/D, Ctrl+I/Tab, Ctrl+O, Ctrl+S; `j`, `k` and the arrows by the rows a wrapped line is drawn in, `gj` and `gk` by text lines | |
| Changes | `r R ~` `` ` `` `` Alt-` `` `i a I A o O . u U Alt-u Alt-U y p P " > < = d Alt-d c Alt-c Ctrl+A Ctrl+X Q q` | `.` repeats the last insert (as Helix's); `Alt-u`/`Alt-U` are undo and redo steps (WEEP's history is no tree); `=` formats the selection ("The last leftovers" below) |
| Shell | `\|`, `Alt-\|`, `!`, `Alt-!`, `$` through the app's shell: 10 s for all of a key's commands together, stopped at the first failure, which is said ("The fixes" below) | |
| Selection manipulation | `s S Alt-s Alt-minus Alt-_ & _ ; Alt-; Alt-: , Alt-, C Alt-C ( ) Alt-( Alt-) % x X Alt-x J Alt-J K Alt-K`, Ctrl+C (when listed), `Alt-o Alt-i Alt-p Alt-n` and the Alt arrows, `Alt-e Alt-b`, `Alt-a` (all siblings), `Alt-I` (all children) | |
| Search | `/ ? n N * Alt-*`, the register `/`, smart case, wrap around | |
| View mode `z`, `Z` | `z c t b m`, `j k` and the arrows, Ctrl+B/F/U/D, Page Up/Down, `/ ? n N`; `Z` sticky | |
| Goto mode `g` | `g e f h l s t c b d D y r i a n p . j k \| w m`, a count before `g` | |
| Match mode `m` | `mm`, `ms`, `mr`, `md`, `ma`, `mi` with `w W p`, the pairs `( [ { < ' "` `` ` ``, `m` (closest pair), `a` (argument, from the text), `f t c T e x` (function, type, comment, test, entry, element: from the tree), `g` (change) | |
| Window mode Ctrl+W | `w v s q o h j k l` and the arrows, each also with Ctrl; `f F` (goto file in a split), `H J K L` (swap), `n s`, `n v` (a new file in a split); a split of `n`, `f` or `:vs {file}` holds that file alone | |
| Space mode | every row but that right; `E` opens the Files tool, as `e` | `'` (last picker: Goto keeps no last query to come back to) |
| Space `G` debug | sticky; `l r b c h i o n v t`, `s t` and `s f` (the Debug tool, which lists threads and frames), `e E`, Ctrl+C, Ctrl+L (the Breakpoints tool, where exception breakpoints, a condition and a log message are edited) | |
| Popup, completion menu, signature help | WEEP's own popups with their own keys; Ctrl+X in insert mode opens completion | Helix's keys in them |
| Unimpaired `[` `]` | `d D` (problems), `g G` (changes), `f t c T e x` (tree), `a` (argument), `p` (paragraph), Space (a line above or below) | |
| Insert mode | Escape, Ctrl+S, Ctrl+X, Ctrl+R, Ctrl+W and Alt+Backspace, Alt+D and Alt+Delete, Ctrl+U, Ctrl+K, Ctrl+H and Backspace, Ctrl+D and Delete, Ctrl+J and Enter, Tab, the arrows, Page Up/Down, Home, End | by default Ctrl+K, Ctrl+H, Ctrl+J and Ctrl+S stay WEEP's (`weep.helix.ctrlKeys`) |
| Select mode `v` | every movement extends (`h j k l w b e W B E t f T F n N`, Home, End, `g g e h l s j k \|`, `Alt-e Alt-b`), `v` and Escape leave | |
| Picker | WEEP's Goto panel and tools | Helix's picker and its keys |
| Prompt | Escape, Enter, the arrows, Ctrl+B/F, Alt+B/F, Ctrl+A/E, Home, End, Ctrl+W, Alt+D, Ctrl+U, Ctrl+K, Ctrl+H, Ctrl+D, Ctrl+S (the word under the cursor), Ctrl+R (a register), Up/Down and Ctrl+P/N (history), Tab and Shift+Tab (completion); a regex prompt shows its result as typed | |

**The model**: selections with an anchor and a head, every command on every selection, the
primary selection (`(`, `)`, `,`, `Alt-,`), counts, the registers (`"a`..., `_` the black
hole, `#` the selection indices, `.` the selections' text, `%` the file's path, `+` and `*`
the system clipboard, `/` the search, `:` the command line, `@` the macro), a value per
selection (a paste gives each selection its own when the counts fit, else all joined; yanked
whole lines paste as lines), macros (`Q`, `q`, a count, `"x`), the jumplist (Ctrl+O, Ctrl+I,
Ctrl+S, pushed by `G`, `gg`, `ge`, searches and `:<n>`), `Alt-.`.

**Typable commands** (`:`): `write`/`w` (and `!`), `update`/`u`, `quit`/`q` (and `!`),
`write-quit`/`wq`/`x` (and `!`), `write-all`/`wa`, `write-quit-all`/`wqa`/`xa`,
`quit-all`/`qa` (and `!`), `buffer-close`/`bc` (and `!`), `buffer-close-others`/`bco`,
`buffer-next`/`bn`, `buffer-previous`/`bp`, `open`/`o`/`edit`/`e`, `new`/`n`,
`vsplit`/`vs`, `hsplit`/`hs`/`sp`, `reload`/`rl`, `format`/`fmt`, `theme` (a bundled
theme's name writes the `theme` setting; none opens the Theme selector),
`set-option`/`set`, `get-option`/`get`, `toggle-option`/`toggle`, `sort`, `rsort`,
`reflow` (hard wrap at `text-width` or the width given), `goto`/`g` and `:<n>`, `pipe`,
`pipe-to`, `run-shell-command`/`sh`, `insert-output`, `append-output`, `earlier`, `later`
(steps), `clipboard-yank`, `clipboard-paste-after`/`-before`/`-replace`, `yank-join`,
`clear-register`, `indent-style`, `character-info`, `config-open`, `config-reload`, `echo`,
`noop`. `lsp-restart` (`weep/smart/restart-servers`: every language server
of the workspace stopped and started again). The
buffers are WEEP's tabs; `:w` saves as `save` does, `:q` closes the tab by `closing.rs`'
rules.

**Options** (`:set`, `:get`, `:toggle`, a config's `[editor]`): `auto-info`, `scrolloff`,
`search.smart-case`, `search.wrap-around`, `text-width`, `line-number` (`relative` numbers
the gutter from the cursor), `cursor-shape.normal`, `.insert`, `.select`,
`jump-label-alphabet` (`gw`'s chars, `a` to `z`). Every other
`[editor]` key is passed over and listed once a load: WEEP's own settings decide the rest
(mouse, line numbers' gutter, soft wrap, auto-pairs, auto-format, the status line, themes).

**The config's keys**: `[keys.normal]`, `[keys.select]`, `[keys.insert]`: a key (Helix's
notation: `C-`, `A-`, `S-`, `ret`, `space`, `minus`, `lt`...) to a command's name, a typable
command (`":w"`), a macro (`"@miw"`), a list of them, or a table of keys (a minor mode of
one's own, or more keys in `g`, Space...), over the defaults. A command WEEP lacks leaves its
key as it was and is named in the load's notification.

### Space mode and the IDE's keys

| Helix | WEEP's action |
|---|---|
| Space `f`, `F` | `goto/file` |
| Space `e`, `E` | `files/jump-to-tool` |
| Space `b`; `ga` | `goto/recent-file` |
| Space `j` | `weep/recent-locations` |
| Space `s`, `S` | `goto/symbol-in-file`, `goto/symbol` |
| Space `d`, `D` | `weep/problems/jump-to-tool` |
| Space `g` | `weep/goto/git` |
| Space `a` | `quick-fixes` |
| Space `r` | `rename` |
| Space `k` | `show-documentation` |
| Space `h`; `gr` | `find-usages` (Helix selects the references; WEEP lists them) |
| Space `/` | `search/jump-to-tool` |
| Space `?` | `goto/action` |
| Space `c`, `Alt-c`; Ctrl+C | `comment-line` |
| Space `C` | `comment-block` |
| Space `y Y p P R` | the system clipboard |
| Space `w` | window mode |
| Space `G` | `debug/debug-in-context` (`l`), `run/rerun` (`r`), `debug/toggle-breakpoint` (`b`), `debug/resume` (`c`), `debug/pause` (`h`), `debug/step-into` (`i`), `debug/step-out` (`o`), `debug/step-over` (`n`), `debug/jump-to-tool` (`v`, `s t`, `s f`), `debug/stop` (`t`), `debug/breakpoints/jump-to-tool` (`e`, `E`, Ctrl+C, Ctrl+L) |
| `gd` | Smart Mode's go to declaration (as vim mode's `gd`) |
| `gD`, `gy` | `go-to-type-declaration` |
| `gi` | `go-to-sub` |
| `]d`, `[d` | `editor/go-to-next-problem`, `editor/go-to-previous-problem` |
| `:format` | `reformat-code`, the whole file whatever is selected |
| `:lsp-restart` | `weep/smart/restart-servers` |
| `gn`, `gp`, `:bn`, `:bp` | the next and previous tab |

A test (`crates/weep/src/helix.rs`) feeds every default binding to the engine and checks that
each action it asks for is one WEEP has.

## The app

- **Keys** (`workspace/vim.rs`, `crate::helix::route`): the interceptor that runs before the
  keymap asks the route: a plain key to the engine (in insert mode to the text input, which
  hands typed chars to the engine), an Alt chord to the engine where bound, a Ctrl chord by
  the list, a named key to an open popup first (Escape closes completion, a second leaves
  insert mode, as with vim mode).
- **The status bar**: the pill `NOR`, `INS`, `SEL` in vim's normal, insert and visual
  colours; the keys pending before the caret's place; the prompt in place of the bar's content
  with its name (`:`, `select:`, `split:`, `keep:`, `remove:`, `search:`, `rsearch:`,
  `pipe:`...); a message or error in place of the crumbs; the recording tag (`@`).
- **The key hints** (`weep.helix.keyHints`, Helix's `auto-info`): data from the engine
  (`Helix::info`: the menu's name, a row per key with Helix's description), drawn in vim
  mode's message box at the status bar's right end, in both skins.
- **Carets and selections**: each selection drawn as a selection, its head's cell as the
  mode's caret.
- **The tree** (`crate::helix::Tree`): the document's syntax nodes (`weep-syntax`'s new
  `nodes`, the trees kept without their parser), its symbols (functions and methods; structs,
  classes, enums, traits, impls and type aliases as Helix's "type") and comments, built only
  before a key that may ask (`Helix::wants_syntax`).
- **Settings**: General has "Helix mode", "Helix key hints" and "Helix config file" after
  vim's rows.
- **The jump labels** (`gw`, `paint_jump_labels` in `editor/vim.rs`): the engine's words and
  letters (`HelixView::jump_labels`), each letter a cell in bold over the word's first chars, the
  background colour on `link`; the first typed, the labels it begins keep their second letter.
- **The prompt's completions** (`HelixView::completions`, `workspace/vim.rs`): a box over the
  command line's left end, a row each with what a command does, 12 at a time and then "1-12 of
  n", the one Tab is on lit. Paths are read from the folder typed (from the workspace's root),
  dot files only once a dot is typed; themes are the bundled ones.
- **The state between runs** (`weep.helix.persistState`, `helix-state` in WEEP's config folder,
  `weep-helix`'s `persist.rs`): the registers (one over 1 MiB left out) and the last 100 of each
  prompt's history, versioned text, by the rules of vim's `vim-state` and the same code
  (`vim_rc::Kept`): read the first time the mode is on, written whole at the quit and once a
  minute while it changed, only by a run that read it.
- **The Keymap tab** (`keymap_view/helix_rows.rs`, the table style): a row per binding with
  Source "Helix", the config's first with "Helix config"; Helix's words as the title, the
  command's name as the id, the modes in When (`Editor, helix normal, select`). The keymap's
  bindings the engine takes with an editor focused end "· Helix takes it", or "· Helix in
  normal, select mode". Both ask `helix::route`, so a chord `weep.helix.ctrlKeys` leaves out has
  no row. `@source:helix` and `@source:helixconfig` filter; Enter on a config row opens the
  config; the shortcut dialog's conflicts name Helix's chords. Vim's rows are as they were.
- **Lists** (`weep.helix.lists`): vim mode's list keys, by the same code, and `ge` for the last
  row; Ctrl+W between the panels and the editor.

## Out, and why

- **Helix's themes**: WEEP's themes are Fleet's format (`weep-theme`); `:theme` takes a
  bundled theme's name.
- **`languages.toml`**, **tree-sitter runtime queries** (`textobjects.scm`, `indents.scm`,
  `injections.scm`) and **LSP configuration** as Helix's file formats: WEEP's languages are
  packs (`docs/plugins.md`), its text objects come from its own tree and symbols, its
  servers from the packs' rows. Helix's queries are MPL-2.0 and stay out.
- **Pickers, the file explorer, the bufferline, the status line's elements, the gutters'
  layout, mouse options**: WEEP's own forms.
- **DAP and LSP of Helix's own**: WEEP's debugger and Smart Mode, reached by action ids.

## Tested, and seen

- `cargo test -p weep-helix`: unit tests of the ranges, the word and find motions, the key
  notation and the default keymaps; `tests/table.rs` (some 175 rows of text, keys and the text with
  its selections marked); `tests/app.rs` (effects, key hints, the prompt, modes and shapes, a
  config's remappings and what it passes over, the tree's keys on a toy tree, a selection the
  app made, which keys the engine takes, registers and the clipboard, macros, paging);
  `tests/random.rs` (random keys on awkward texts, 400 rounds a test with a fixed seed:
  no panic, selections apart and in the text, `u` back to the start and `U` to the end;
  `WEEP_HX_ROUNDS` and `WEEP_HX_SEED` set others).
- `tests/real_hx.rs`: some 380 cases, and the last empty row's by combination (two fifths of them unless `WEEP_HX_ALL=1`), of text and keys run in the real `hx` 25.07.1 in a PTY and
  compared with the engine's text, all equal; skipped with a message when `hx` or `script` is
  not on PATH (run: `nix-shell -p helix`, then the built test). What the oracle corrected
  while building: `J` joins once whatever the count on one line; a word object's "around"
  takes the blanks after, else before; `mi"` with the cursor on a quote finds nothing; `mim`
  on a bracket takes the pair around it; `S` keeps an empty piece at the start; `&` aligns by
  the selections' ends; `%s` leaves the first match the primary; insert mode's `Alt-d` stops
  at the word's end.
- `weep-settings` (which mode acts, the keys), `weep-syntax` (`nodes`: siblings, the kept
  trees answer as the tree), `weep` (`helix.rs`: Alt chords as keys, the route, the config's
  path rule, a load's summary, the tree in chars, every asked action exists).
- Screens (`tools/fleet-probe/scenes/helix.json`, `xprobe.py`, both skins): see the record
  below.

### Seen on the screens (2026-12-24)

WEEP alone (Fleet has no Helix mode), release build, `xprobe.py` on Xvfb at scale 2, a small
Rust file, the scene `tools/fleet-probe/scenes/helix.json` in the Fleet skin and the same
scene with `"weep.skin": "tui"`:

- **Normal mode**: the pill `NOR`, a block on the cursor's char; after `w` twice the word `main`
  selected with the block on its last char, the status bar's position that char's (1:7, not
  the gap after it).
- **Select mode** (`v`, `j`): the pill `SEL` in vim's visual colour, the selection over two
  lines, an underline under the head's char.
- **Insert mode** (`i`, a typed `X`): the pill `INS`, a bar caret, the text typed through
  WEEP's own input.
- **Several selections**: `%`, `s`, `left`, Enter gives two selections, "2 carets" in the
  status bar, each with its head's cell marked; while the `select:` prompt is open the
  matches show as typed. `C` twice gives three cursors in a column, "3 carets". `Alt-s` on
  two lines selected with `x` splits them in two (the Alt chord reaches the engine).
- **Key hints**: after `g`, `m`, Space and Ctrl+W a box at the status bar's right end with
  the menu's name, a row per key in the link colour and Helix's description; the pending key
  (`g`, `m`, `space`, `C-w`) before the position in the bar. In the tui skin the same box on
  the grid. A notification in the tui skin's bottom right corner lay over the box's lower
  rows (seen with rust-analyzer's "Failed to discover workspace"); since the same day the box
  moves clear of it (`hints_shift`, `workspace/vim.rs`), seen in both skins.
- **The command line**: `:wq` and `search:right` in the status bar's place with a caret;
  `:nope` answers "no such command: 'nope'" in the error colour; `Q` shows "Recording to
  register [@]" and the recording tag beside the pill.
- **Both modes on** and a `helix.toml` with a remapping, an unknown command and an option
  WEEP does not take: one notification says Helix mode is the one in use, one names
  `keys.normal.Z`'s unknown command and the `[editor]` option passed over (`mouse`), each with
  "Edit Helix Config File"; the remapped `q` extends the line selection; `:config-open` opens
  the file in a tab.

What the first look found and was fixed: the status bar's position was the head's gap (one
past the block); it is the block's char now, and the scroll follows it. The gutter's line numbers were
hidden with the mode on (vim's `nonumber` rule reached it); they follow `editor.lineNumbers`
now.

With the mode off (the default settings, the same file, `wd` typed): no pill, the keys typed
as text, the gutter and caret as before. `quiet.py` against a build of the base commit was run
in the second pass, below.

## The second pass (2026-12-24)

What the first pass left, taken up the same day: the keys the table then had as not built (all
but Space `'`), Tab in the prompt, the state between runs, the Keymap tab's rows, Helix's keys in
lists, `:lsp-restart`, and the probe scene, which had tested nothing under `quiet.py`.

**From the real editor** (`hx` 25.07.1 in a PTY):

- `gw` puts its labels on the words after and before the cursor in turn, nearest first (`aa`
  the next word, `ab` the one before), on words of two or more letters, digits or underscores;
  the jump selects the word and is a jumplist entry; in select mode it extends to the word's far
  end; a letter no label has ends it.
- `]g`, `[g`, `mig` select a run of changed rows whole; where rows were deleted, the first char
  of the line after; on a row with no change they do nothing.
- `Alt-a` from a keyword takes the named nodes beside it; `Alt-I` on a node with no children
  does nothing.
- An entry is a `pair` or a list's element; `mi` on a pair takes the key or the value under the
  cursor; `[e` goes to the entry whose end is nearest before the cursor.

27 results of the tree keys (siblings, children, entries in JSON and TOML, tests in Rust, Python
and Go) were recorded from `hx` and are a test on real trees
(`helix.rs`, `the_trees_keys_do_as_the_real_helix_did`).

**Where WEEP goes its own way**: `hx` 25.07.1 as nixpkgs ships it has no query for `x` in
HTML, XML or TSX and none for `T` in JavaScript, where its keys do nothing; WEEP takes the
elements of HTML and JSX from the tree and the tests `weep-syntax` knows (JavaScript, Python, Go,
Java, Kotlin, C#, F#, C++, Rust). In Rust `hx` takes the function after a tested one for a test
too (`]T]T` on a plain `fn b` below a `#[test]`); WEEP takes only functions under a `test`
attribute. `]T` in `hx` leaves the attribute out, WEEP as well.

**Seen on the screens** (release build, `xprobe.py`, Linux, both skins unless said; the scene
`helix.json` and scratch scenes):

- `gw`'s labels over every word in view, the second letters alone after `a`, the word selected
  by the jump; the completions of `:wri`, Tab's choice lit and typed, `:theme`'s three, `:o`'s
  files and folders; Space `G`'s hints; a split swapped by Ctrl+W `H`; `Ctrl+W n s` with a
  scratch file.
- `]g` and `mag` on a README with two rows added select both; `jj` in a wrapped line stands on
  its second row, `gj` on the next text line.
- In Files: `jj`, `ge` and `gg` move the row, Ctrl+W `l` goes back to the editor.
- `:lsp-restart`: rust-analyzer's process ended and another started, the hints back after.
- The Keymap tab: Helix's rows, `@source:helix goto`; Ctrl+F's row marked "· Helix in normal,
  s...", Ctrl+U's "· Helix takes it" (the marks in the Fleet skin only).
- `helix-state` written within the minute; put into a fresh run's config folder, its register
  is pasted by `P` and its last command comes back with `:` Up (Fleet skin only).

Not looked at: the debug keys in a live debug session, and anything on macOS or Windows.

**Off changes nothing**: `quiet.py` with a build of 28486327 beside this one, the setting absent,
on `splits`, `tabs`, `spell`, `smart`, `editor`, `find` and `surface`: both start the same
programs, and of 50 shots a build 46 are equal to the pixel (within 8 of 255). The four others,
opened: the caret's blink in three (`smart` declaration, `splits` saved and undone-left) and in
`tabs`' tooltip the path of the run's own folder, which carries the build's name.

## The fixes (2026-12-24)

Thirteen defects of a review, each a test in `tests/fixes.rs` or `tests/outside.rs`, and in
`tests/real_hx.rs` where `hx` 25.07.1 has an answer (its `CONFIG_CASES` run both editors with a
`[keys]` table).

**Positions and outside edits.** The buffer may change between two keys: a save that trims
blanks, a reload from disk, another view, an undo of the app's. The selections, a regex prompt's
origin, `gw`'s labels, the jumplist and `g.`'s place are moved through the edit log at the next
key; when the log no longer reaches back they are clamped to the text. What `Alt-o` grew from is
forgotten. `outside.rs` edits the text at each such point, and plays 600 rounds of random keys
with random outside edits.

**Between keys** the block carets, the status bar's position and the scroll follow the live
cursor (`HelixView::carets`, `cursor`): where the app moved it (Go to line, a declaration, an
undo, a search result), that place is drawn at once and is where the next key starts.

**Insert mode**

- `.` runs the command that began the insert again, without the count it had, then what was done
  in it; a count on `.` repeats the whole. All as `hx`; so for a key bound to
  `["move_char_right", "insert_mode"]` only the insert is repeated.
- A step is what a key came to, so `jk` bound to Escape leaves no `j` in what `.` types.
- Ctrl+R: each caret has its own value, whole; carets past the last value take that one again.
- Keys held for a longer binding (`j` of `jk`) wait with no time limit, as in `hx`; Escape types
  them and stays in insert mode, and a second `j` types both. Anything that goes round the
  engine types them first: a chord of WEEP's keymap (Ctrl+S), a completion accepted, a click,
  composed text, the focus lost. A save by `autoSave`'s delay leaves them waiting; they are
  written with the next save.

**Escape** can be bound in `[keys.normal]` and `[keys.select]`. It first lets go of a pending
key or an open menu, whatever it is bound to; a count is passed to it.

**Limits**, all estimates and all said in the status bar's line:

| What | Limit | Why |
|---|---|---|
| Copies one key makes (a count on `p`, `R`, `>`, a line opened; a replayed macro's text) | 16 MB (`MAX_MADE`) | a count goes to 1,000,000; a paste of one value once is never refused |
| Lines `o` opens, selections `C` makes | 100,000 (`MAX_COUNTED`) | each is a caret |
| A macro or `.` replayed, matches stepped through | 10 s (`KEY_TIME`) | the engine runs on the main thread |
| All shell commands of one key together | 10 s (`SHELL_TIMEOUT`, vim mode's) | the same |

A counted change over its limit is refused whole. A replay or `C` stops where it is; what was
done stays and is undone by `u`. A shell key changes nothing unless every command ended well;
`$` takes a failed command as "drop this selection" and goes on, but no time left ends it.

**`]a`, `[a`** read the text once. Arguments inside a `{}` body are found; a body, an array's
elements and a condition in parentheses are none; the selection takes the comma, as `hx`'s.

**`:reflow`** takes from each line its own indent only. A comment mark is a prefix only where
every line has the same one, else it is a word. The first line keeps its indent, the others take
the second line's, as in `hx`; a one-line comment's new lines keep its mark (`hx` drops it).
Words are parted by spaces alone, which stay as they are inside a line: a tab or a no-break
space is part of a word (since 2026-12-27; `hx` too).

**The tree** is asked only for what a key names (`Helix::wants_syntax`): `miw` builds nothing.

**Where WEEP goes its own way**: `hx`'s `.` after an insert with Ctrl+R leaves the register's
text out and swallows the next key; WEEP types what the register holds now. `hx` types a `w` for
Ctrl+W after a held `j`; WEEP deletes the word.

**Seen on the screens** (release builds of c63e80a4 and of the fixes, `xprobe.py`, Linux, both
skins): Go to line 150 left the old build's view and block at 1:7, the new one's stand on row
150 in the view's middle; an undo of a deleted first line from the file's end left the old view
there, the new one shows the line put back; `zzj` and Ctrl+S with `jk` bound wrote `zz` before
and `zzj` now. Not looked at in the app, tested in the engine alone: a declaration, `]d`,
bookmarks, a paste and a console's second send (they move the same cursor), the held key under a
completion, a click or a lost focus, and the shell's and the counts' messages.

**Off changes nothing**: `quiet.py` with both builds, the setting absent, on `tabs`, `editor`,
`find`, `smart` and `surface`: the same programs start, and 38 of 40 shots are equal (within 8 of
255); the two others differ in a box of the caret's size (its blink) and in the tooltip with the
run's own folder.

## The last leftovers (2026-12-25)

**The row after a final line break.** The text of a file that ends in a line break has one row
more, empty. What `hx` 25.07.1 does there, asked with some 6,000 combinations of texts, ways to
the row and keys (`the_empty_last_row_is_as_the_real_helixs`), and WEEP now too:

- `j`, a count, `C` and Ctrl+F reach it; `ge`, `G` and `:n` stop at the last line of
  text. In select mode `j` does not go there. `k`, `h` and `b` go back as from any row;
  `gl` stays.
- There is no char under the cursor: `x`, `X`, `d`, `J`, `R`, `r` do nothing, `v` takes the line
  break before it. `i`, `a`, `p` and `P` write at the text's end; `o` opens a line with the
  indent of the last line, `O` one with none; Ctrl+B and `zk` do nothing once the top is shown.
- `%` ends there with the head on the last line break, so `%j` goes to the row.
- `%s$` keeps its empty matches but for one at the selection's end.
- Found beside it and matched: `c` on whole lines leaves one line with their indent; `g.` is the
  end of the primary selection's edit; `o` with two selections on a line opens two.

WEEP's own way stays in three places, which the test leaves out: whole lines pasted after a last
line that has no line break get one; the indent `c` leaves in a bracket is the line's own; `>`
indents by the file's own indent.

In the app the row is drawn, numbered and holds the caret; vim mode goes on hiding it
(`vim_hides_last_row`).

**A split with the new file alone.** `Ctrl+W n`, `Ctrl+W f`/`F` and `:vs`/`:hs {file}`
(`Effect::SplitAlone`) open a split that holds only what they name, a second view where the file
is open elsewhere. A file `Ctrl+W f` does not find is said and nothing is split (`hx` opens an
empty file of that name). The new file is a scratch file whatever `createScratchOnNewFile` says.
Vim mode's splits are as they were.

**`=` formats the selection** (`Effect::FormatSelection`, `format_selection`). `hx` asks the
server's range formatting; with no such server it says so and changes nothing, and it refuses
several selections. WEEP does the same in its own words. One thing is WEEP's: where the project's
Prettier stands in for the server's formatter, `=` runs it on the range, as Reformat Code does.
`:format` and Reformat Code do the whole file in Helix mode.

**Seen on the screens** (release builds of the commit before and of this, `xprobe.py`, Linux,
Fleet skin): `jj`, `jjihi` and `CC` on `one`, `two` (also in the tui skin); the block on row 3 where the old build
stops on row 2; `Ctrl+W n v`, `Ctrl+W f`, `:vs`; a name not found; `=` with clangd on the second
of three functions (the old build formatted all), on three selections, with no server, and with
Prettier 3.8 on a line of JavaScript; `j` through a wrapped last line and `k` back; the same file
in vim mode and with both modes off, as before. Not looked at: macOS and Windows.

## The second review (2026-12-27)

Five defects, each now a test; the cases with an answer from `hx` 25.07.1 are in
`tests/real_hx.rs`.

- **Alt+D in insert mode with several carets in one word** deleted text past the word, or
  panicked: the carets' ranges overlapped. They are joined now (`weep_text::union`). The edits
  below it (`Cursor::replace_ranges` and its two sisters) are safe in themselves: ranges that
  overlap or leave the text are cut to what is left of them (`apart`), and a debug build asserts.
  Vim mode had the same with several carets in insert mode's Ctrl+W and Ctrl+U, `>`, `<`, `gq`,
  and `r` and Ctrl+A on whole lines: what carets share is changed once. A plugin's edit whose
  parts overlap is refused with a notification; a completion's extra edit over the word itself is
  left out.
- **A case of several chars**: `~`, `` ` `` and `` Alt-` `` give `STRASSE` for `straße`, as `hx`.
  Vim mode follows Vim 9.2 and Neovim 0.12, a char for a char: `gU` makes `ß` `ẞ` and leaves `ﬁ`
  and `ŉ`; `:s` with `\U` leaves `ß`.
- **A char of several code points is one**: an accent over its letter, a joined emoji, a flag
  (Unicode's extended grapheme clusters, the crate `unicode-segmentation`). Every selection of
  normal and select mode ends between two such chars, a movement steps over one and `r` puts one
  char in its place (`text.rs`: `next`, `prev`, `widened`).
- **`:reflow`** kept no no-break space (above, "The fixes").
- **A state file of a format this WEEP does not know** (`helix-state`, `vim-state`; a newer
  WEEP's) was written over at the first save. It is left as it is, and nothing is kept in it that
  run; standard error says so.

**Limits.** In insert mode the arrows, Backspace and Delete are the editor's own, a code point at
a time. A `\r` and a `\n` side by side, which only a paste can bring, are two chars. The drawn
block has the width it always had, on the first code point of a char.

**Where WEEP goes its own way**: Alt+D, Delete and Ctrl+K up to the text's end after `a` or `o`
take the last line break with them, where `hx` puts one back and can move the caret; `r` over
flags puts one char for each, `hx` one more in all; `:reflow` counts a tab's columns, fills each
line as far as it goes and keeps an empty line, where `hx` counts a tab as none and evens the
lines out.

**Seen on the screens** (release builds of c475862f and of the fixes, `xprobe.py`, Linux):
`foobar baz qux` with carets before `f`, `b` and `b`, then Alt+D: the old build leaves `ux` with a
selection, the new one two blanks and `qux` (both skins). In the Fleet skin, `l` onto a joined
emoji selects all of it where the old build stood on its first code point, and one more `l` is
past it. A `helix-state` and a `vim-state` with a header `2`: the old build had written its own
over each after a minute, the new one left both; a `helix-state` of this format is still written.
Tested in the engines alone: the cases, `:reflow`, vim mode's carets. Not looked at: macOS and
Windows.

## Left

- Edits at 100,000 selections take some 10 s (`~`, `r`, `d`; release build), as before the
  second review.

- Space `'` (last picker): Goto keeps no last query.
- Helix's keys in single-line fields: a field's normal mode (`weep.vim.fields`) runs vim's engine
  on a caret, and Helix's keys act on selections; Helix's own prompts have no normal mode either,
  Escape closing them, which is what a field does with Helix mode on.
- An undo tree for `:earlier 5m`.
- After an insert with `a` undone by `u`, `hx` has one char more selected than WEEP.
- `]D` and `[D` go to the last and first problem by going round from the end, through WEEP's
  next and previous problem actions.
- An Alt+Shift chord of another layout than US on macOS and Windows, where gpui gives the key and
  Shift only.
