# Roadmap: a Fleet base, then the JetBrains IDEs' tools

Revised 2026-12-22 (the packs' state; M10 recorded 2026-12-02). WEEP has one goal in two phases.

**The goal.** One native program a developer can stay in for many languages:
Fleet's editor and frame, with the tools the other JetBrains IDEs give each
language added to it, so that the work RustRover, CLion, GoLand, PyCharm,
WebStorm, IntelliJ IDEA, Rider and DataGrip are each opened for can be done
in one window.

**Phase 1, the Fleet base (M0 to M8, built; closed by M10, which measured it against Fleet once more).** A faithful clone of JetBrains
Fleet 1.48: the shell, the editor, Files, Search, Goto, Git, Terminal, Run,
Settings, themes and keymaps, then Smart Mode and the debugger fed by LSP and
DAP servers instead of Fleet's IntelliJ backend. Fleet stays the reference
for every surface Fleet has.

**Phase 2, the IDEs' tools (M9 onward).** What the IDEs have and Fleet lacks,
taken one language at a time and rebuilt on open servers and tools. M9 (the
Rust tools, from a probe of RustRover) was the first of these and set the
method. "Phase 2" below holds the rules, what the IDEs share, and the order.

Collaboration, remote workspaces, the JetBrains account, AI and telemetry are
out of scope in both phases.

## What stays simple

Fleet's own aim was this one: a light editor that opens at once on a folder
and becomes an IDE, for whatever language is in it, when Smart Mode goes on.
Fleet 1.48 already names settings keys for Python, Go, Java, Node.js, PHP,
.NET and clangd. So phase 2 carries on what Fleet set out to do. What made
Fleet simple was never a short feature list. It was that the tools stay out
of sight until asked for, and that there is no project model, no wizard and
no settings tree per language. Phase 2 keeps that, and "Rules of admission"
below makes it checkable: with no file of a language in the workspace, WEEP
looks and costs exactly what the Fleet base does.

## How "done" is measured

In phase 1 "faithful" is measured, not felt. A milestone ends when:

- the probe scenes for its surfaces pass `tools/fleet-probe/compare.py`
  (edges within 1 logical px of Fleet, colours exactly the theme's values),
- `tools/fleet-probe/coverage.py` shows every action, settings key and
  theme key the milestone claims,
- `docs/fleet-probe.md` records where each new constant came from.

`docs/probe-plan.md` describes the probes and harnesses this depends on.

A phase 2 surface has no Fleet to be measured against, so its test is
another one ("When a phase 2 milestone ends", below).

## Where the numbers come from

Fleet's distribution describes most of its own surface as data, and the
inventory script reads it (`tools/fleet-probe/inventory.py`, output in the
gitignored `tools/fleet-probe/out/`). Fleet 1.48.261 has:

| Table | Count | WEEP covers (2026-11-03, after the first M7 pass) |
| --- | --- | --- |
| Action ids with a default chord (`fleet/keymap/fleet.json`) | 203 | 145 |
| Action ids described in plugin `documentation.yaml` files | 204 (385 with the above) | – |
| `settings.json` keys described in `documentation.yaml` files | 430 | 104 |
| Theme `colors` keys | 684 | 199 |
| Theme `textAttributes` keys | 157 | 43 |
| Icons (`frontend/icons/dark`) | 441 | mapped by hand so far |
| Keymap presets shipped | 8 (fleet, intellij, ij-classic, visual-studio, vscode, sublimeText, eclipse, emacs) | format only |

The colour keys group by UI component and are the best available map of
Fleet's widget set. Each milestone names the groups it consumes:

```
button 108   editor 43    problemsWidget 36  terminal 32   tileButton 32   inputField 30
toggleButton 30  ghostButton 28  vim 21  checkbox 20  tab 19  combobox 18  banner 16
dropdown 16  snippetProgress 16  ai 16  listItem 15  notification 14  pillButton 14  popup 12
chat 10  remote 10  snippet 10  icon 9  link 9  text 8  survey 8  tooltip 8  gitBranchTag 6
scrollbar 6  scrollToBottom 4  progressBar 4  highlight 4  shadow 4  tree 4  dragAndDrop 3
smartMode 3  search 3  statusBar 3  toast 3  background 2  border 2  completion 2  diff 2
settings 2  shortcut 2  tag 2  focusOutline island layout parameterInfo progressSpinner
progressInline separator
```

## Deliberate departures

Kept short on purpose; everything not listed here follows Fleet.

- **tree-sitter, not TextMate.** Fleet's non-Smart highlighting is TextMate
  grammars; WEEP uses tree-sitter mapped onto Fleet's `textAttributes` keys,
  which gives the same colours with better scoping and also powers
  expand/shrink selection, folding and bracket matching without a backend.
- **LSP and DAP, not the IntelliJ backend.** Smart Mode becomes "a language
  server is attached"; the lightning icon, states and colours stay Fleet's.
- **Native Markdown preview.** Fleet renders previews in an embedded
  Chromium (JCEF); WEEP paints Markdown itself (`markdown_preview.rs`, parsed
  by `weep-markdown`), fetching nothing: raw HTML shows as its source, a
  remote image or one outside the workspace as a box with its alt text.
- **Settings file.** WEEP reads `~/.config/weep/settings.json` with Fleet's
  keys, falling back to Fleet's own `~/.config/JetBrains/Fleet/settings.json`
  so an existing Fleet setup carries over.
- **No JVM, no telemetry, no account.** Nothing phones home; nothing needs a
  login.
- **Junctions.** Where an upright gap between islands meets a level one (a
  T or a cross), a press drags every gap meeting there at once, each along
  its own axis, as tiling window managers do; Fleet takes one gap at a time.
  No setting or action (`tiling::junctions`, `workspace/junctions.rs`;
  `docs/fleet-probe.md`, "Junctions").
- **Program status and safe closing** (M13). A terminal's tab says
  what its program reports about itself, and closing a busy terminal asks
  first and can be undone; Fleet does neither. The behaviour is Rex's.

## Built so far: the Fleet base (M0 to M8) and M9

Sizes: S is a day or two, M a week, L a few weeks, XL longer.

### M0 Scaffold (done, commit 883cb9e)

Toolbar, Files island, editor island with tabs, status bar, Fleet theme and
keymap formats, four gpui-free library crates, measured constants at zoom 2.0.

### M1 Shell fidelity (done, 2026-11-02)

The frame looks right in every static configuration before more surfaces
are added to it. Batches 1–3 ran against Fleet and WEEP on Windows
(`docs/fleet-probe.md`, third pass); the `editor` and `light` scenes pass
`compare.py` on every island, tab-row and status-bar edge. Left for later:
shared buffers across splits (a split-right copy is its own editor until
M2), the overflow glyph in a narrow panel's tab row, the Windows caption
on the other platforms (they keep the desktop's title bar, as Fleet does),
and the island shadow, which Fleet does not draw (the `shadow.*` keys are
the popups').

- `zoomLevel` support: one scale factor applied to every metric, with the
  `zoom-in`, `zoom-out`, `reset-zoom` actions; this is also what lets probes
  at zoom 2.0 be compared with WEEP at 1.0.
- Panels: left, bottom and right islands with draggable splitters, minimum
  sizes, persisted widths, `hide-active-panel`, panel tab rows with more than
  one tool, the `+` tool chooser. Since the tab-drag pass (2026-12-05,
  `docs/fleet-probe.md`, "Tab dragging and splits"): a panel splits once into
  two halves (top and bottom for the left and right panels, left and right
  for the bottom one), tool tabs drag within a row, to another panel or half,
  and among the editor's tabs; halves, tab places and tool places are not
  kept across a restart yet.
- Editor tabs: hover and modified states, close button (`ff.tabCloseButtonOnTheLeft`),
  overflow scrolling, drag to reorder (Fleet's drag since the tab-drag pass:
  the 6 px threshold, the live gap, the five drop zones of a split, a drop
  on a panel), `tabs/close-other-tabs`,
  `tabs/close-tabs-to-the-right`, `tabs/close-saved-tabs`, `tabs/reopen-closed-tab`,
  preview tab (`editor.previewTab`).
- Splits: `split-right`, `unsplit`, `focus-*-split`, `move-tab-to-*-split`.
  Since the tab-drag pass the editor region is a split tree, nested in both
  directions (`tiling.rs`), and the `left`, `right`, `top` and `bottom` forms
  of both actions go by direction.
- Tooltips (`tooltip.*`), focus outline (`focusOutline`), scrollbars
  (`scrollbar.*`) on every scrolling surface, separators, island shadow.
- Light theme pass and theme switching at runtime; `themes/*.json` from
  `~/.config/JetBrains/Fleet/themes` and `~/.config/weep/themes`.
- Settings: `weep-settings` crate reading Fleet's keys (start with `theme`,
  `zoomLevel`, `editor.*` display keys, `files.*`), live reload.
- Probes: batches 1–3 in `docs/probe-plan.md`.

Theme groups: `tab`, `tooltip`, `scrollbar`, `focusOutline`, `island`,
`layout`, `separator`, `shadow`, `border`, `background`, `text`, `icon`.

### M2 Editor core (built 2026-11-02; the M2 scenes run against Fleet on the Mac, fifteenth and sixteenth passes)

Everything Fleet's editor does to a plain text file. Built in one pass on
2026-11-02 against the batch 5 measurements (`docs/fleet-probe.md`, fourth
and fifth passes). What batch 5 did not measure is marked "estimate" in
`theme.rs::metrics` and in the probe record; the scenes `find`, `fold` and
`wrap` ran on both editors on the Mac (`docs/fleet-probe.md`, fifteenth to
seventeenth passes) and corrected the find bar, the replace row, the fold mark's
click, rendered spaces, the wrap rule, the find bar's Tab order and focus
ring, its current match on reopening, when it pushes the text down, the text
it hides, the status badge under it and the fields' focus border (1 px on
whole device pixels), its width, the query's font, the toggles' glyphs and the
soft wrap's width; the eighteenth pass the gutter's width against the font
size and the line count. Still open from them: the Outline and VerticalThin carets, the status badge's cut-out over wrapped
text (square corners, a shaded word), and the
sticky lines (the fixture has no Rust file longer than the window). Left for later: the smooth caret (`editor.caretSmoothAnimation`
is read, not animated), an "in selection" button on the find bar (the mode
engages by itself when the bar opens on a multi-line selection; whether
Fleet also shows a toggle is unprobed), the breakpoint hint circle in the
hovered gutter (M8), the `editor.guides` ruler colour (no theme key names
it; it uses `editor.indentGuide`), and the spacing and error
details of the "Jump to" card (`goto/line`, M7).

- Done: one document per open file (`crates/weep/src/document.rs`), shared by
  every tab and split that shows it; each view keeps its own cursor, folds
  and scroll, which follow the other views' edits through the buffer's edit
  log (`weep-text`'s `Cursor::sync`). Undo and the dirty state are the
  document's. The `splits` scene (WEEP only) shows it.
- Done (batch 5, `surface` and `surface2` scenes): the editor surface
  measured and drawn as Fleet does: rounded selection rows with the newline
  cell and the empty-row stub, the current-line wash under a selection,
  `identifier.underCaret` boxes on every whole-word occurrence,
  `editor.brace.match` on the bracket pair (the grammar's pair first, the
  text scan's for plain text), indent guides with the caret block's in
  `.current`, the caret-line (`editor.currentLine.scrollbarMark`) and
  search-match scrollbar marks.
- Done: multiple carets (`editor/add-caret-above|below`,
  `editor/add-carets-to-ends-of-selected-lines`, `select-next-occurrence`,
  `select-all-occurrences`, `unselect-occurrence`, Alt+click), every edit
  at every caret in one undo step; a paste of N lines into N carets.
- Done: the find and replace bar (`crates/weep/src/find.rs`; `find`,
  `replace`, `replace-one`, `replace-all`, `next-occurrence`,
  `prev-occurrence`) at batch 5's geometry, with the match-case, words and
  regex toggles (`inputField.*`, `toggleButton.*`), the match counter, the
  search kept to a multi-line selection, `editor.useSelectionForSearch`, and
  `$1` groups in regex replacements (`weep-text`'s `search` module, on the
  `regex` crate).
- Done: `expand-selection` (the camel hump, the word, then the enclosing
  syntax nodes), `shrink-selection` (back through the same steps),
  `editor/move-caret-to-matching-bracket`, folding (`editor/expand-folding`,
  `editor/collapse-folding`, the gutter chevrons on hover, the `{…}` mark
  from `editor.foldedMark.*`, `editor.showFoldings`) and the sticky lines
  (`editor.showStickyLines`, `stickyLinesMaxCount`), all from tree-sitter
  (`weep-syntax`'s `structure` module: `SyntaxTree::expand|shrink|folds|
  matching_bracket|errors`).
- Done: rendering options from settings: soft wrap (`editor.softWrapEnabled`,
  `editor.guideToSoftWrapBy`; word-wrapped at the view's width through a
  display map of buffer rows to display rows), `editor.guides` and
  `showVisualGuides`, `showIndentGuides`, `renderWhitespace`, `lineNumbers`
  on/relative/off, `caretShape` (line, block, underline) and
  `caretBlinkingEnabled`, `activeLineHighlightEnabled`, `showScrollbarMarks`,
  `distractionFreeMode` (no tabs, the editor area centred),
  `centerEditorHorizontally`, `lineSpacing`, `fontFamily|Size|Weight|
  Features|ligatures`.
- Done: editing behaviour: the indenter (`enableIndenter`: a level after an
  opener, the closer on its own line, a typed closer re-indented),
  auto-pairs (insert, step over, wrap a selection, backspace both),
  `editor.tabSize`, `editor.indentStyle`, `editor.autoDetectIndentation`,
  `.editorconfig` (`weep-settings`'s `editorconfig` module: indent style and
  size, end of line, trim and final newline), `trimTrailingSpacesOnSave`
  (caret rows kept), `autoSave` and `autoSave.delay`,
  `editor/change-line-endings` (also a click on the status bar's LF/CRLF),
  encoding and language in the status bar, `toggle-case`, `wrap-line`,
  `comment-block`, `editor/paste-from-history` (the editor's own copy
  history), `goto/line`, the big-file confirmation
  (`localBigFileMinimumThreshold`).
- Done: scratch files (`createScratchOnNewFile`, `--scratch`, in WEEP's
  `scratches/` folder), `new-file` (a name prompt, the file created in the
  Files tree's folder), `files/rename`, `files/delete` (confirmed) on the
  tree's selection or the active tab's file.
- Probes: batch 5 (`surface`, `surface2`, run); `find`, `fold`, `wrap`
  (WEEP's side run, Fleet's side and the comparison still to do).

Theme groups: `editor` (43), `highlight`, `inputField`, `toggleButton`,
`ghostButton`, most `textAttributes`.

### M3 Workbench tools (built 2026-11-02; batches 6, 7 and 8 measured)

The tools Fleet has without a backend, each in Fleet's island. Built in one
pass on 2026-11-02 from what Fleet's own files say (its local storage holds
the Goto panel's view state and the Search tool's query model,
`docs/fleet-probe.md`, sixth pass) and from the popups batch 5 caught, then
rebuilt the same day to what the `goto` and `popups` scenes showed on Fleet:
the Goto popup is 680 wide with four tab chips (Goto, Actions, Tools, Text
Search), filter buttons under the field, 26 px rows and the preview under
the list; `find-in-path` opens its Text Search tab; menus have 28 px rows
and submenus. The dialogs, toasts and the panel's Search tool are still
estimates (Fleet's help site was retired in December 2025, so its pages are
no longer a source). The Settings tool followed from batch 8 the same day
(`docs/fleet-probe.md`, seventh pass): Fleet's pages as an editor tab, every
row bound to its key with the default read off the page, and the
Notifications popup under the bell replaced the panel tool; the same pass
added the inline rename, "Open in Split", the changed-on-disk pill, the
find bar's push-down and the gutter's breakpoint hint. Left for later:
the Settings tool's AI page (the Plugins tab is built, `docs/plugins.md`
step 4) and the
workspace scope (the ninth pass settled `autoSave`'s three values, the
modified-value mark, the shortcut overlay and the dialog-less Delete, all
built), the `showShortcuts`
overlay and `inputSequenceTimeoutMilliseconds` (gpui owns chord timing),
a notification's actions
and the `banner.*` bands (the on-disk change is a popup-coloured pill, built),
and Goto's typed mode prefixes,
which no source shows. (The Snapshots tool, `restoreWorkspacesOnStartup` with
the empty state, and the Search tool's path scope were built in M10; the Files
tool's "Find in Files..." on a folder scoping Text Search to it came with the
audit of the old leftovers branch.)

- Done: the Goto panel (`crates/weep/src/goto.rs`): `goto/everything`,
  `goto/file`, `goto/symbol` and `show-file-symbols` (tree-sitter symbols,
  `weep-syntax`'s `symbols` module), `goto/action` (every action id WEEP binds,
  with its chord), `goto/tool`, `goto/recent-file` (the recent files lead the
  empty list, as Fleet's `RecentNavigationEntity` rows do),
  `show-recent-workspaces`, `toggle-goto-preview` (a read-only editor under
  the list, shown by default as Fleet stores it), `goto_panel.showShortcuts`,
  `ff.previewAndPrioritiseFileSymbolsInGotoEverywhere`; Shift+Enter opens in
  a split, Tab switches lists. The matcher and the file index are
  `weep-search` (`fuzzy`, `files`), the index walked with the `ignore` crate.
- Done: `find-in-path` and `replace-in-path` as the Goto popup's Text
  Search tab (Fleet's own place for them): the match-case, words and regex
  toggles, the folder and file-mask fields, Fleet's limit of 100, one row
  per match with the matches in `search.match.*`, open documents searched
  with their unsaved text, Replace and Replace All through the documents
  (one undo step each) and on disk for the rest,
  `ff.searchInBigUnindexedFiles`; the Search tool in the panel
  (`crates/weep/src/search_tool.rs`, `search/jump-to-tool`) shows the same
  results as a tree. The engine is `weep-search`'s `grep` module.
- Done: the Files tool: `files/new-folder`, multi-select (Ctrl and Shift),
  `files/delete` on every selected row, drag and drop onto a folder
  (`dragAndDrop.*`), `toggle-hidden-files`, `files.keyboardNavigation`
  (highlight mode with its cursor rectangle), `open-in-associated-application`,
  `files/show-in-file-manager`, `copy-path`, the right-click menu and
  `show-context-menu`.
- Done: popups and chrome (`menu.rs`, `dialog.rs`, `notifications.rs`):
  context menus for the tree, the tabs and the editor with Fleet's rows and
  submenus (`Open In ›`, `Go To ›`), the main menu with Fleet's nine
  submenus (`popup.*`, `listItem.*`), Fleet's confirm dialog for
  deletes, big files, unsaved changes and `warn.before.quitting`
  (`button.primary|secondary|dangerous.*`), toasts and the Notifications tool
  (`toast.*`, `notification.*`) fed by what used to go to stderr, the
  unread dot on the toolbar's bell.
- Done: windows: `show-recent-workspaces` opens another window on a root
  from `layout.json`; the toolbar's buttons dispatch their actions.
- Done: keymap presets: the `keymap` setting names a preset file copied to
  `~/.config/weep/keymaps/<name>.json`, merged over Fleet's defaults.
- Done: `local-history/make-snapshot` writes a copy under WEEP's
  `local-history/` folder.
- Probes: batches 6, 7 and 8 as the `goto`, `popups`, `settings` and
  `dialogs` scenes, run on both editors (the `compare.py` pass is still to
  be run on the popups and settings pairs; the confirm dialog is still to
  be caught).
- Done: the Settings tool (`open-settings`): `settings_schema.rs` holds
  Fleet's pages (sections, groups, labels, keys, control kinds, defaults);
  `settings_view.rs` draws them at the measured values and writes each
  change to WEEP's `settings.json` through `settings::set_value`.

- Goto panel: `goto/everything`, `goto/file`, `goto/symbol` (file symbols
  via tree-sitter, `show-file-symbols`), `goto/action`, `goto/tool`, recent
  files, `goto_panel.showShortcuts`, `toggle-goto-preview`.
- Search tool: `find-in-path`, `replace-in-path`, `search/replace`, result
  tree, preview, `ff.searchInBigUnindexedFiles` behaviour; a ripgrep-style
  engine over the workspace (`grep-searcher`/`ignore` crates).
- Files tool completion: `files/new-folder`, rename, delete, drag and drop
  (`dragAndDrop.*`), `toggle-hidden-files`, `files.exclude`,
  `files.compactDirectories`, `files.selectOpenedFile`, `files.openFileMode`,
  `files.toggleFolderMode`, `files.keyboardNavigation`, multi-select,
  `open-in-associated-application`, `show-context-menu`.
- Popups and chrome: context menus and the main menu (`popup.*`,
  `listItem.*`, `shortcut.*`), notifications and the notifications tool
  (`notification.*`, `toast.*`), banners (`banner.*`), confirm dialogs
  (`confirm-dialog`, `alternative-confirm`), `warn.before.quitting`.
- Windows: recent workspaces / empty state (`show-recent-workspaces`,
  `restoreWorkspacesOnStartup`, `showEmptyStateOnLastClosedWindow`),
  `toggle-full-screen`, `minimize-window`, multiple windows.
- Settings tool, the rest: the AI page (Plugins: built, `docs/plugins.md` step 4), the modified-value
  mark (`settings.modified.indicator`), the workspace scope, `tileButton`
  and `pillButton` states, the rows whose keys the documentation does not
  name.
- Keymap presets: load any of Fleet's eight preset files from the user's
  config; `keymap` setting; `showShortcuts` overlay;
  `inputSequenceTimeoutMilliseconds` for chords.
- Local history (`local-history/make-snapshot`, snapshots tool).
- Probes: batches 6–8.

### M4 Git (built 2026-11-02; batch 10 measured)

Begun with what the shots on hand show (`docs/fleet-probe.md`, eighth
pass): the `weep-git` crate (branch and per-file status through the `git`
binary) and the Files tree's names coloured and badged by status. Batch 10
ran that evening (ninth pass) and gave the gutter's line-status bars with
their popup and the branch tag's menu, then the Git tool (status rows with
staging, commit, unsynced commits) and the History tool
(`git/file-history`). The rest followed the same night (tenth pass): the
blame column (`git/toggle-blame`), the Changed Files tab (`diff_view.rs`:
cards per changed file, git's hunks paired side by side with the file's
syntax colours, staging, Revert, the Copy menu), `diff/two-files` and
`diff/with-clipboard` on the same view, `git/push` and `git/pull` off the
main thread with `git.push.confirm`, `git/revert` with `git.revert.confirm`,
the Git tool's filter and chip menus, the History tool's chips, the Git
submenus, Fleet's two-chord git shortcuts in the keymap, and dates in the
machine's zone.

Single hunks followed on 2026-12-01 without Fleet (`docs/fleet-probe.md`,
"Single hunks staged"): each change in the Changed Files tab has its own
checkbox, on its first row in the new numbers' column, that stages or
unstages that change alone and shows it half staged when the index holds
part of it (`[x]` `[-]` `[ ]` in the tui skin). `weep-git` builds a patch
of the chosen `-U0` hunks and feeds it to `git apply --cached` (with
`--reverse` to unstage), and `Repo::revert_hunk` reverses one on disk
(no control calls it yet: Fleet's form for it is unknown). Tested on real
repositories for new, deleted and renamed files, no final newline, CRLF
with and without `core.autocrlf`, and names with spaces, quotes and
non-ASCII. Looked at on WEEP's screen on Linux (2026-12-01, not against
Fleet): each change staged and unstaged alone, checked against `git diff
--cached`, half staged once edited again, the tui marks, an untracked
file added from its change. That fixed the file's own checkbox, which
showed a half-staged file as checked and unstaged it all on a click, and
a new or deleted file's extra empty row. The checkbox's form is the ninth
pass's; one per change rather than per row is an estimate.

"Create New Branch...", the three panes for a conflict and a change's "»"
reverting it came with M10, in Fleet's measured forms. Left for later: a Fleet pass over the estimates the tenth pass lists
(the filter and chip menus, the dialogs' wording, the fold's wave) and over
the hunk checkbox.

- Status colours in the tree and tabs (`vcs/*` icons, `tree.*`), line
  status in the gutter (`editor.showLineStatus`), branch tag in the toolbar
  (`gitBranchTag.*`), `git.autoFetch` and `git.fetchInterval`.
- Git tool: changes view, commit (`git/commit/*`), history
  (`git/history/*`, `git/file-history`), `git/toggle-blame`, `git/pull`,
  `git/push`, `git/revert` with `git.revert.confirm` and `git.push.confirm`.
- Diff viewer (`diff.*`, `diff/two-files`, `diff/with-clipboard`,
  `new-diff-tab-tool`, `git.enable3WayDiffView`), `ff.expandGitDiffByDefault`.
- Shell out to `git` as Fleet does (`git.discoverGitManually`); `git2` only
  if speed demands it.
- Probes: batch 10.

### M5 Terminal (built 2026-11-02; batch 9 measured)

Built in one evening (`docs/fleet-probe.md`, eleventh pass): the
`weep-terminal` crate wraps `alacritty_terminal` 0.25 (the PTY, the parser,
the grid, the scrollback and the selection are Alacritty's; ConPTY on
Windows) behind a gpui-free API of profiles, key encoding, a grid snapshot
and the 256-colour table, tested on its own including a real shell. The
app's `terminal.rs` paints the snapshot at `terminal.fontSize` x
`terminal.lineSpacing` with the 32 `terminal.ansiColors.*` keys, takes
typed text through the platform's text input and every other key through
`weep_terminal::keys`, and the workspace keeps one tab per shell in the
bottom panel (`workspace/terminals.rs`). Batch 9 ran on Fleet twice the
same evening (the `terminal` and `terminal2` scenes): the grid's inset, the
tab's icon, title, close cross and focused colours, the selection's extent,
the right-click menu and the toggle were measured or read off the shots and
the `terminal` pair passes `compare.py` on the island, tab-row and
first-row edges.

Closing a window closes its terminals without asking (on macOS the last
one too, where the app stays open). Nothing more is sent or waited for: a
program that ignores its terminal closing can run on, past a quit too.

- Done: `terminal/new-tool`, `terminal/toggle` (hides the panel when its
  terminal has the focus, else shows one focused), `terminal/jump-to-tool`,
  `terminal/new-with-profile` (a menu of the profiles), `terminal/select-
  default-profile` (the Settings tool at Tools > Terminal),
  `terminal/edit-profiles`, and on a focused terminal `terminal/copy`,
  `terminal/paste` (bracketed when the program asked), `select-all-terminal`
  and `terminal/clear`; Fleet's five terminal keymap rows added to the
  bundled keymap, which is a subset of Fleet's file; the `+` chooser and
  Goto's Tools list open a terminal; `close-tab`, the tab's cross, its menu
  and the shell's exit close one.
- Done: profiles: `terminal.profiles` rows (Fleet's `{name, program,
  args}`) plus the shells found on the machine (`pwsh`, `powershell`, `cmd`;
  `$SHELL`, `bash`, `zsh`, `fish`, `sh`), `terminal.profile.default` by
  name, `launchTerminalOnOpen`.
- Done: settings: `terminal.fontFamily|fontSize|lineSpacing|fontWeight|
  fontFeatures`, `terminal.caretShape` (null is the editor's),
  `terminal.lineCapacity` (the scrollback), `terminal.copyOnSelection`,
  `terminal.enableFocusEditorOnEsc` and `enableFocusPanelsInApps`,
  `terminal.clearTerminalOnCmdK` (the Goto chord clears instead),
  `terminal.useMacOptionAsMeta`, `terminal.bell` (sounded since the
  terminal-port lane).
- Done: the tab as batch 9 shows it: the tool icon, "Terminal", a close
  cross, the `selectedFocused` colours while the shell has the focus (every
  panel tab now takes them while its panel is focused), a tooltip with the
  profile and the folder; the selection washes only the row's text; the
  right-click menu with Fleet's rows and chords (Page Up/Down on
  Shift+PageUp/PageDown, Line Up/Down on Alt+Up/Down); the caret from the
  editor's colour; `scrollToBottom.*` on a button shown only while output
  arrives behind a scrolled-back view.
- Probes: batch 9 as the `terminal` and `terminal2` scenes, both editors;
  the driver gained a `wheel` step.
- Done later (2026-12-01): the terminal's search bar, Fleet's `find` on a
  focused terminal (Ctrl+F, Cmd+F on a Mac; the menu's Find row): the
  editor's find bar hosted by the terminal (`FindBar::detached`, no replace
  row), searching the screen and the scrollback through Alacritty's grid
  regex search (`weep_terminal::Terminal::search`), with match case, whole
  words and regex, the counter, next and previous round the ends, the view
  scrolled to the current match, every match painted and kept right as
  output arrives. Fleet's own bar was never shot: its look is the editor's
  bar in the terminal's corner, an estimate (`docs/fleet-probe.md`, eleventh
  pass). Looked at on WEEP's screen on Linux (2026-12-01, not against
  Fleet): opening, the counter over screen and scrollback, stepping round
  and scrolling back, the toggles, a bad regex's message, new output,
  Escape, the menu's Find row, the editor's own bar, and the tui skin's
  command line. A step now keeps the current match clear of the bar, which
  had hidden one in the grid's top-right corner.
- Done later (2026-12-02, ported from `roadmap-leftovers`): mouse reporting
  to a full-screen program that set xterm's 1000, 1002 or 1003, in the
  legacy, UTF-8 (1005) or SGR (1006) bytes, the wheel one report a notch
  through the same encoder (`weep_terminal::mouse`), cells from the pixel
  placement; Shift keeps the mouse WEEP's, the right button opens WEEP's
  menu as Fleet's does (`docs/fleet-probe.md`, "Ported leftovers:
  terminal-port").
- Done later (2026-12-02, ported from `roadmap-leftovers`): paths and URLs
  as links, in Fleet's form (a URL or a relative path with a line
  underlined and opened by a click, an absolute path in `link`'s colour and
  opened by Ctrl+click, a file at its `:line:column` through Goto's parser),
  and `terminal.bell` sounded through the platform's bell
  (`weep_terminal::links`; `docs/fleet-probe.md`, "Ported leftovers:
  terminal-port").

Left for later: pixel scrolling (Fleet shows a part row at the bottom
after a wheel notch; the amount per notch was not pinned down), the caret's
blink (no shot caught Fleet's caret), the tooltip on one line with an ellipsis, the
cross's hover colour, Fleet's profile chooser popup (WEEP shows a menu), the
keys without an effect in WEEP (`terminal.fontHinting`, `fontSmoothing`,
`TypeAheadLatency`, `enableTypeAheadInTerminal`, `shellIntegration`,
`outputBufferLines`, `terminal.tool`, `ff.alignTerminalByGrid`: WEEP always
aligns by the grid), and Fleet's empty editor state, which batch 9 caught in
passing (three shortcut cards over "No recent files").

### M6 Run and problems (built 2026-11-02; batch 11 measured)

Built in one night from the `run` scene (`docs/fleet-probe.md`, twelfth
pass), which ran on Fleet first: the `weep-run` crate holds Fleet's
`.fleet/run.json` as data (serde over Fleet's field names, unknown keys
kept, a scan for each row's `"type"` line) and runs a configuration as a
child process whose lines arrive through a channel; the app's `run_tool.rs`
is the tab per started configuration in the bottom panel, `run_popup.rs`
the Run & Debug popup in the Goto popup's frame, and `workspace/runs.rs`
the actions. Problems come from tree-sitter's `ERROR` and `MISSING` nodes
(`weep-syntax`'s `SyntaxTree::problems`, cached per document): the
underline, the scrollbar mark, the status badge, the widget and
`editor/go-to-next|previous-problem` read them. On the `run` pair,
`compare.py` finds the badge, the gutter's run icon and the bottom island's
edges within 0.7 of Fleet's (one inner edge of the check mark's stroke at
1.3); the popup's and the card's edges were measured by hand to the same
tolerance (`docs/fleet-probe.md`, twelfth pass). The fixture gained two `command` rows and a `cargo` row in run.json
and `misc/broken.json`, `misc/broken.rs`.

- Done: `.fleet/run.json` (`name`, `type`, `program`, `args`, `cargoArgs`,
  `workingDir`, `environment`, `environmentFile`, `dependsOn`,
  `allowParallelRun`); `command` rows run their program, `cargo` rows run
  `cargo`, other types say so in a notification; `run.environmentFile` as
  the default environment file; the Run & Debug popup (`run-and-debug`,
  the toolbar's run button): the field runs a typed line through the shell,
  Recent rows (`run.recentConfigurationsSize`, 3 as Fleet's, persisted in
  `layout.json`), the workspace's rows sorted by name as Fleet sorts them
  (run-gaps) with Run and a "..." menu (Edit Configuration, Delete
  Configuration), "Edit Run Configurations..." (the file written from a
  template when absent), `run/delete-configuration` (Shift+Delete) through
  the open document or the file; `run/run-in-context` (the row at the caret
  in run.json, else the last run, else the popup), `run/rerun` (the shown
  tab's command again in the same tab), `run/stop`,
  `stop-run-configurations`; the run tab's icon per type with a badge when
  the exit code was not 0, its close cross, `close-tab`; the gutter's run
  icons (`editor.renderRunInGutter`, `ff.runIconsAfterLineNumbers`), a
  click on one running the row.
- Done: problems: the 2 px underline and the scrollbar mark from
  `problem.error`, the status badge (`editor.showFileStatus`) with Fleet's
  tooltips, the widget with its tag, sliders and close buttons, the card,
  the expanded row and the hints, `editor/go-to-next-problem` (Ctrl+E) and
  `editor/go-to-previous-problem`, Escape closing the widget,
  `editor.markupWithoutSmartMode`, `editor.showTooltipOnHover` with
  `editor.hoverTooltipDelayMs`.
- Probes: batch 11 as the `run` scene, run on both editors.
- Done later (ported leftovers, run-port): `dependsOn` and
  `allowParallelRun` as Fleet 1.48 does them, probed on both editors: the
  dependencies run first, depth first and each once (`weep_run::run_order`),
  in the one run tab whose title follows the configuration running, the
  next one after each end (after an exit 0 only: run-gaps, below), nothing more after a Stop,
  a window's close or a quit; Rerun orders the row again; a row with a
  cycle or an unknown name is greyed in the popup; a running row without
  `allowParallelRun` asks "Stop and Rerun" and its tab takes the start, one
  with it gets a tab of its own; debugging a row runs its dependencies first
  (`docs/fleet-probe.md`, "Ported leftovers: run-port").

Left for later: Fleet's Build Output tool (the project-import log, nothing
without a backend), the sliders
button's menu (unknown), the hovered error's tooltip against Fleet, a click
on the gutter icon against Fleet, the "..." icon's size, and LSP
diagnostics (M7). Paths in the output are links since the terminal-port
lane (2026-12-02), as the terminal shows them.

### M7 Smart Mode via LSP (XL; first pass built 2026-11-03, batch 12 half run)

Built in one pass without Fleet, then corrected the same night from the
`smart` scene played into the user's Fleet (`docs/fleet-probe.md`,
thirteenth pass): the completion popup, its documentation pane, the
parameter info card, the Smart Mode card under the lightning and the status
bar's symbol crumbs now follow Fleet's measurements; the declaration,
usages and diagnostics surfaces stay estimates (the Fleet run derailed on
the Jump-to prompt before them). Fleet's Rust Smart Mode turned out to be
rust-analyzer as well, so WEEP and Fleet answer from the same server.
the `weep-lsp` crate speaks the Language Server Protocol to a server on its
pipes (JSON-RPC framing on two threads, the handshake, typed requests whose
answers come back with their ids, the server's own requests answered or
handed up, positions in whichever of UTF-8, UTF-16 or UTF-32 the server
negotiated, edits as char-range changes, snippets as plain text, semantic
tokens decoded and mapped onto Fleet's `textAttributes` keys, Markdown as
plain lines), tested against the real rust-analyzer (ready, hover,
definition, completion, tokens, shutdown). The app's `workspace/smart.rs`
runs one server per language (rust-analyzer, found on `PATH` or through
rustup), feeds it the open documents (what changed on every edit, see
below) and asks on the editors' behalf; `editor/smart.rs` paints the popups. Every size of the
new surfaces is an estimate until the `smart` scene runs on Fleet with Smart
Mode on (the fixture now has a `Cargo.toml` so both sides can load it).

- Done: the lightning (`smartMode.background.enabled|error`,
  `smartMode.border.loading`): off, starting (the server's progress in the
  tooltip), on, failed; its menu (Enable/Disable, Restart Language Servers;
  the choice kept per workspace in `layout.json`); the server's messages as
  notifications; `rust-analyzer.*` settings keys handed to the server as
  its configuration.
- Done: diagnostics as the documents' problems (`problem.error|warning|
  warning.weak|info`, the widget's warning and weak cards and tags, the
  badge following the worst severity, the quick fixes of the expanded
  problem as rows under its message), semantic highlighting
  (`editor.semanticHighlighting`) laid over tree-sitter's spans and moved
  through edits until the next answer.
- Done: `completion` and `smart-completion` (the popup at the word, rows
  with a kind icon, the label with the matched chars in
  `completion.match.text`, the detail right-aligned, filtered by the Goto
  matcher as you type, Enter or Tab accepting with the item's edit, its
  additional edits (imports) in the same undo step and a snippet's first
  tabstop selected, the auto popup after `completion.autoPopupDelay` on a
  word or trigger char), `show-documentation` (the popup's documentation
  pane, else the hover at the caret; also on the pointer resting on a
  symbol after `editor.hoverTooltipDelayMs`), `show-parameter-info` (the
  active parameter in `parameterInfo.match.text`, re-asked as the caret
  moves, opened by `(` and `,`).
- Done: `go-to-declaration` (also Ctrl+click), `go-to-type-declaration`,
  `find-usages` as Fleet's inline usages (the fifteenth pass: a panel laid
  between the caret's line and the next through the display map's interline
  blocks, the usages without the declaration grouped by file in its left
  third, the selected one in a read-only preview on the right with the path
  under it; `editor.interline.*`; ↑ ↓ ← → Enter and Escape, a double click
  opens; `crates/weep/src/usages.rs`),
  code vision (`editor.showCodeVision`, the fifteenth pass's "4
  implementations" over `pub struct Record`: the server's code lenses,
  resolved, as 18.5 px rows above their lines that the display map lays
  between the 22 px ones, the title in 10.2 px Inter from the line's first
  non-blank column in `editor.interline.text.default`, `.hovered` under the
  pointer; a click lists the lens's locations in the inline usages panel
  headed "Implementations", or goes straight to the only one; rust-analyzer
  is told WEEP handles `rust-analyzer.showReferences` so it sends them, and
  its runnables are left to the gutter's run icon; asked again on
  `workspace/codeLens/refresh` and after a "content modified" answer, an
  older answer never replacing a newer one),
  `back` and `forward` over the positions jumped from, `rename` (inline,
  below; the server's edit applied across open documents and files on
  disk), `quick-fixes` (a menu
  at the caret), `apply-primary-quick-fix`, `optimize-imports`
  (`source.organizeImports`), `reformat-code` and `editor.formatOnSave`,
  `workspace/applyEdit` from the server.
- Menus: the editor menu's Quick Fixes..., Refactor ›, Go To ›, Reformat
  Code and Git › rows; the main menu's Code rows.
- `goto/line` as Fleet's "Jump to" card in the Goto frame
  (`crates/weep/src/jump_to.rs`): `(+/-)line:(+/-)column`, signed values from
  the caret, and Fleet's error for a value that does not fit (what the probe
  did not settle is listed in `docs/fleet-probe.md`, "Jump to, built without
  Fleet").
- Done (2026-12-01): run icons in Rust sources (`editor.renderRunInGutter`),
  from rust-analyzer's `experimental/runnables` (`weep_lsp::runnables`), asked
  for with the code lenses: at `fn main`, tests, test modules, doctests and
  benches, one to a row. They move with their lines, and one whose name is
  edited hides until the next answer; only the last request's answer, about
  the text as it still is, is shown (`run_icons.rs`,
  `workspace/smart/runnables.rs`). Icon, menu and clicks are run.json's; each
  starts a configuration made in memory, named after the server's label
  ("run debuggee"), its arguments kept separate.
  `docs/fleet-probe.md`, "Run icons in Rust sources", lists the estimates
  (all of it but the icon, its menu and `fn main`'s name). Looked at on
  WEEP's screen on Linux (2026-12-01, not against Fleet): icons at `fn
  main`, the test module, each test, a doctest (on its doc comment's first
  line) and a bench; they moved with their lines, the menu opened, Shift+click
  and Ctrl+Shift+R ran with the right `cargo` lines.
- Probes: batch 12 as the `smart` scene (run on WEEP and partly on Fleet,
  thirteenth pass; the declaration, usages and diagnostics shots are still
  to take on Fleet).

- Done: inlay hints (`textDocument/inlayHint`, `editor.showInlayHints`),
  asked for the whole file when the server is ready, after an edit, on
  `workspace/inlayHint/refresh` and when the setting goes on (never while
  it is off), and moved with the text until the answer, or hidden where
  an edit leaves their place unknown.
  They are in the text the shaper gets, never in the buffer; everything that
  maps a column to a place, or a place to a column, goes through
  `crates/weep/src/editor/inlay.rs`, wrapping and vertical movement too.
- Done (2026-12-01): the inline rename, as a field over the name
  (`editor/rename.rs`; the typing is in `editor/name_edit.rs`, when it opens,
  ends and is done in `workspace/smart/rename.rs`). A field, not new text in
  the line: the wrapping, the hints, the carets, the clicks and the input
  method all map the buffer's line, and would each need a second mapping.
  The server's edit is only good for the text `prepareRename` was asked
  about, so the name stays out of the buffer. The field closes as soon as
  the text or the run of the server is another one, and the edit's own
  checks (`weep_lsp::stale`) are as they were. `rename.selectOnRename`
  selects the name; the server's other occurrences in the file are marked
  (`editor.rename.entries`). All of its look and behaviour is an estimate
  (`docs/fleet-probe.md`, "Inline rename"). Looked at on WEEP's screen on
  Linux (2026-12-01, not against Fleet): placement beside hints, on a
  wrapped row and at zoom 1.5, `rename.selectOnRename` both ways, typing,
  the other occurrences, Enter across two files, Escape, a click outside
  and a change on disk. That found and fixed two defects: the caret jumped
  to the last replaced occurrence after Enter (a server's edits now leave
  the carets in place), and a reload put the caret at the file's end (it
  now replaces only what differs).
- Done (2026-12-01): incremental `didChange` (`weep_lsp::sync`) for a server
  that takes it: one range and its new text, found by comparing the text
  the server has with the buffer's, in the server's encoding, never
  splitting a char or a CRLF. The whole text is sent until the server is
  ready, to any other server (also one whose sync kind is None or missing),
  and when a lone CR comes before the range's end (servers disagree on
  whether it ends a line). Edits far apart send what is between them too.
- Done (2026-12-02, ported from `roadmap-leftovers`): Home and End by the wrapped row
  first, then by the line, as Fleet's go; Fleet has no caret at a wrapped row's end (one
  offset, drawn at the next row's start, as WEEP's) and adds carets by the line while it
  moves them by the wrapped row, as WEEP does (`docs/fleet-probe.md`, "Ported leftovers:
  smart-port").
- Done (2026-12-02, ported from `roadmap-leftovers`): `complete-statement` without a
  server, from the line and the syntax tree (`weep_syntax::complete_statement`; Fleet 1.48
  does nothing visible with it on this machine, so every form is IntelliJ's, an estimate:
  `docs/fleet-probe.md`, "Ported leftovers: smart-port"); a statement over several lines is
  read whole, from where the tree says it starts, and nothing is done inside a string or a
  comment (`docs/fleet-probe.md`, "Leftover gaps: editor-gaps").

Left for later: a Fleet pass over the inlay hints' estimates
(`docs/fleet-probe.md`, "Inlay hints"), their tooltips, links and edits
(the server's `tooltip`, label parts' `location` and `textEdits` are not
read; Fleet 1.48 shows, follows and writes none of them, so they wait for a probe of
an IDE: `docs/fleet-probe.md`, "Ported leftovers: smart-port"), asking for the rows in view alone in a large file,
a probe of Fleet's run icons at tests,
a probe of Fleet's inline rename (its look, `editor.rename.current|entries`
and `editor.renamePostline.*`, whether the other occurrences change as the
name is typed), `rename.autoRenameOnTyping` (a row in Settings that does
nothing: only its key and default are recorded, not what it does), Fleet's
own panel for a code vision click (unprobed: WEEP's is the inline usages
panel) and the separator between two lenses on one row, `insert-snippet` (Fleet's
`snippets.json` format is unread),
`show-quick-fixes-preview`, `go-to-next|prev-history-item` (what Fleet's
history items are is unprobed), the inline completion keys (AI), `toolchains`, servers for the other
languages, a `cargo check` run's diagnostics shown as they arrive (the
server's `checkOnSave` runs; its progress shows in the lightning's tooltip),
and Fleet's Smart Mode popup under the lightning (WEEP shows a menu).

### M8 Debugger via DAP (L; built 2026-11-04, batch 13 run 2026-11-05, the rest built 2026-11-05)

Built in one pass without Fleet, by five agents split by file ownership over
a skeleton of shared types (`docs/fleet-probe.md`, nineteenth pass, lists
every estimate). The `weep-dap` crate speaks the Debug Adapter Protocol to an
adapter on its pipes (Content-Length framing on worker threads, the
initialize / launch or attach / initialized / setBreakpoints /
configurationDone handshake, requests queued until it is done, 0-based lines
against the protocol's 1-based ones, Rust's pretty printers loaded from the
toolchain), tested against the real lldb-dap (Xcode's on macOS; `PATH`, the
versioned LLVM paths and `lldb-dap.exe` elsewhere, unverified). Line
breakpoints live in one app-wide store (`breakpoints.rs`) keyed by path; the
debug sessions in `debugger.rs`; `workspace/debug.rs` starts them from run
configurations.

- Done: breakpoints in the gutter (a click, `debug/toggle-breakpoint`,
  `toggle-enabled-breakpoint`, `remove-breakpoint`, `editor.showBreakpoints`):
  enabled, disabled and not-verified looks with tooltips, lines that follow
  edits (a deleted line takes its breakpoint), kept per workspace in
  `layout.json`; the execution point (`debug.currentFrame` and an arrow, top
  frame and caller).
- Done: sessions from `.fleet/run.json`: a `cargo` row is built with JSON
  messages (its output in the Debugger Console) and its bin or test
  executable launched (`weep_run::cargo`); a `command` row's program launched
  directly; `debug/debug-in-context`; Debug in the Run & Debug popup (a
  button on cargo rows, Shift+Enter); the toolbar's debugging state;
  `debugger/attach-to-process` (the user's processes in a Goto-framed list).
  On a stop: the threads, the stack, the first scope expanded, the watches
  re-evaluated, the frame's file opened and the Debug tool shown.
- Done: `resume`, `pause`, `step-over`, `step-into`, `force-step-into`
  (lldb's step-into), `step-out`, `stop`; the Debug tool (frames, variables,
  watches with `add-watch`, `edit-watch`, `delete-watch`), the Breakpoints
  tool, the Debugger Console (output and an evaluate field); their
  `jump-to-tool` and `new-tool` actions; the floating debug panel
  (`editor.showFloatingDebugPanel`); `quick-evaluate-expression` and the
  value on hover while stopped. Both skins.
- Done (2026-11-05, the rest of the list, three agents; `docs/fleet-probe.md`,
  twenty-third pass): conditions, log messages and hit counts (`hitCondition`)
  and exception breakpoints (the adapter's `exceptionBreakpointFilters`, WEEP's
  own "Rust: on panic" as a function breakpoint on `rust_panic`, off by
  default) in the store, the protocol and `layout.json`; a panic stop reads
  "Panic: <message>" and selects the first frame of the user's code;
  `debug/drop-frame` (Backspace/Delete in the frames list: `restartFrame`
  where the adapter has it, else LLDB's `thread return`, which returns to the
  caller after the call rather than re-running it); expanded variables kept
  across stops (by their names' path under the function); `runInTerminal`
  answered with a Terminal tab (WEEP never asks for it: Fleet has no run.json
  key, and Xcode's lldb-dap launcher cannot be attached to on macOS); undo
  brings back a deleted line's breakpoint and move-line carries breakpoints
  with their text.
- Done (2026-11-05, twenty-fourth pass, `debug-rest` scene, run on both):
  the gutter run icon as Fleet's: a click opens Run '<name>' (⇧⌘R) / Debug
  '<name>' (⌥⌘R) with the "⇧Click on icon to Run, ⌥Click to Debug" hint,
  Shift+click runs, Alt+click debugs, a right click does nothing; Alt+click
  in the editor always adds a caret (Fleet has no quick evaluate on a click,
  and `debug/quick-evaluate-expression-with-click` is not offered, so WEEP
  binds none); the Breakpoints tool lists line breakpoints only, as Fleet's
  (the properties pane and the exception group stay in the code behind
  `SHOW_BREAKPOINT_EXTRAS`), with a row menu (Remove Breakpoint ⌫, Disable
  Breakpoint); Fleet's empty tool for Breakpoints and Debug (`empty_state.rs`,
  the Debug tool's "Run & Debug ⌘R" button), the Debug tool back to it once
  every session has ended; no dimmed library frames; no tooltip over an open
  menu.
- Done (2026-12-01): Debug on the source files' run icons (M7), for cargo
  runnables that build one named target: a single test debugs its own test
  executable with its filter as the arguments. Doctests, benches and other
  programs' runnables have Run alone. Run on Linux (2026-12-01) with
  nixpkgs' lldb-dap 21.1.8 (`nix-shell -p lldb`) on `PATH`, which
  `weep-dap` found: Alt+click on a test's icon built it, launched it and
  stopped at a line breakpoint in the test. The thread shown was first the
  harness's main one: lldb-dap's first `threads` answer after the stop
  missed the test's thread, and the session preferred that list to the
  thread the stop named (fixed). With that lldb-dap, two of `weep-dap`'s
  own lldb tests fail (`rust_expressions_through_lldb`: no Rust value
  formatters on `&points[0]`; `a_panic_stops_on_the_rust_panic_breakpoint`:
  the `rust_panic` function breakpoint is not verified); the other ten pass.
- Probes: batch 13 as the `debug` scene (twentieth to twenty-second passes)
  and batch 13b as `debug-rest` (twenty-fourth). Fleet 1.48's quick evaluate
  shows nothing for Rust (Go to Action or ⌥⌘E), so WEEP's popup stays an
  estimate.
- Done later (ported leftovers, run-port): undo and redo are symmetric for
  breakpoints: a line an undo deleted (the typing of a line that then got a
  breakpoint) brings its breakpoint back on the redo, as the undo of a
  delete did, each while its step is on its stack (a new typed edit forgets
  the redo's), and a line coming back after a move-line was undone first is
  found by its text in what the undo or redo put in (`breakpoints::Removed`).

Rust's value formatters and the panic breakpoint under nixpkgs' lldb-dap on
Linux were fixed in M9 (an LLDB regex breakpoint in place of the function
breakpoint; with lldb-dap 21.1.8 all 19 of `weep-dap`'s lldb tests pass).

Left for later: adapters for other languages (none installed here, and Fleet's
run.json keys for them are unknown); `java.debugger.*` (Java, likely never).

### M9 Rust tools (L; the first of phase 2; built 2026-12-01 and 02, not against Fleet)

Fleet has none of this. The features come from a probe of JetBrains RustRover
2026.3.1.1 (outside the repo, `../rust-rover-probe/`), rebuilt on what
rust-analyzer, lldb-dap and cargo give: RustRover's own engine and debugger
front end are not used and nothing of it is copied. `docs/rust-tools.md` is
the milestone's record: the sources, the decisions, each lane's status, what
was seen on a screen and what is left. Built in two phases by six agents split
by file ownership: the gpui-free libraries first, then the app over a skeleton
of shared types, as M8 was. Every form, word and colour of the new surfaces is
an estimate (`docs/fleet-probe.md`, the M9 sections), made from pieces already
measured against Fleet. An id Fleet lacks is WEEP's own: an action under
`weep/`, a settings key under `weep.` (the table is in `docs/weep-ids.md`).

- Done, in the editor: a line's worst problem at its end
  (`weep.editor.showInlineProblems`) and the related spans of a diagnostic
  labelled ("value moved here"), rust-analyzer's echo hints left out so an
  error counts once; gutter marks for implemented, implementing and recursive
  items (`weep.editor.showGutterMarks`); coverage stripes
  (`weep.coverage.showInGutter`); the macro expansion popup
  (`weep/expand-macro`).
- Done, tools: Tests (`weep-run::testing`: libtest's JSON on a stable
  toolchain through a runner helper, text as the fallback, nextest; the tree,
  rerun failed, `run/test/show-comparison-failure` as a diff tab, debug a
  test); Call Hierarchy; Cargo (`weep-cargo`: packages, targets, features as
  check boxes written to `rust-analyzer.cargo.features`); Coverage (through
  `cargo llvm-cov` or the bare llvm tools, a table per file); Memory,
  Disassembly and Parallel Stacks beside the Debug tool; data breakpoints in
  the Breakpoints tool.
- Done, elsewhere: the linter's status and menu in the status bar (check or
  Clippy, run, cancel; a settings change reaches the running server without a
  restart); "Apply fix" rows under the compiler's machine-applicable
  suggestions in a cargo run's output; `Cargo.toml` help (`weep-crates`:
  version hints, outdated warnings with a fix, completion of names, versions,
  features and keys, from cargo's local cache alone unless
  `weep.cargo.registryLookups` is on); a step filter for the standard library
  and dependencies.
- Fixed on the way, from M8: the panic breakpoint and the pointer summaries
  under nixpkgs' lldb-dap (both of M8's failing lldb tests pass), the first
  stop's stale thread list, another frame's variables shown after selecting a
  frame.

Left for later: what each lane lists under "Left" in `docs/rust-tools.md`;
the cargo feature keys are global while the choice is per workspace (WEEP has
no per-workspace settings file); a cargo run row's output now passes through
cargo's JSON messages and is not compared with Fleet's run tab again; light
theme, macOS and Windows unseen; out of scope by design: borrow and type
errors while typing, Change Signature, full Rust expression evaluation, the
profiler.

## Phase 2: the IDEs' tools

### The fact that sorts everything

The JetBrains IDEs are one program, the IntelliJ Platform, with a language
plugin and a customization plugin each. Read off the installs on 2026-12-02
(bundled plugin folders; eight IDEs on build 263: CLion, DataGrip, GoLand,
IntelliJ IDEA, PyCharm, Rider, RustRover, WebStorm):

- **48 plugins are in all eight.** Among them the platform's own tools
  (`platform-structureView`, `-problemView`, `-bookmarks`, `-todo`,
  `-recentFiles`, `-navbar`, `-testRunner`, `-execution-serviceView`, `-vcs`,
  `-tasks`, `-structuralSearch`, `-ssh`), `vcs-git`, `terminal`,
  `DatabaseTools` with `grid-plugin`, `profiler-asyncOne`, `textmate`,
  `json`, `yaml`, `xml`, `markdown`.
- **The web stack is in seven of the eight** (JavaScript and its debugger,
  CSS, HTML, ESLint, React, the HTTP client, Docker, GitHub and GitLab), and
  in six Node.js, Vue, Tailwind, Prettier and Vite. DataGrip leaves all of
  them out, GoLand the second group.
- **What is one IDE's own is small or far off.** RustRover: its
  customization plugin alone. GoLand 8 plugins, PyCharm 9, WebStorm 8,
  DataGrip 8, CLion 25 (clangd, the test frameworks, CMake's neighbours,
  embedded boards), Rider 38 (the .NET front end, game engines, profilers),
  IntelliJ IDEA 57 (Kotlin, Gradle, Maven, JUnit, then mostly Spring and
  Jakarta EE).

The same installs' descriptors were then compared id by id (the platform
diff, `../jetbrains-probe/platform/reports/00-platform-diff.md`; read, never
run, and no class file opened):

- **The frame is shared, what runs is not.** Of 5,190 action ids, 2,739 are
  in all eight; of 409 settings pages, 106; of 59 status bar items, 34. But
  of 130 run configuration types 4 are, of 42 breakpoint types 1, of 2,905
  inspections 171.
- **Three slots recur for every language:** a tool window for its build tool
  or package manager (Cargo, make, Gradle, NuGet, Python Packages, Vcpkg), a
  status bar item for its toolchain or engine, and one for its checker.
- **The IDEs run language servers and debug adapters themselves** where
  JetBrains has no engine of its own to prefer. By the names of the
  registering classes: the TypeScript server in seven of eight, Tailwind and
  Vue in six, Pyright, Pyrefly, Ruff, ty and Zuban in PyCharm, and debugpy
  over DAP in PyCharm with launch providers for pytest, unittest, tox,
  Django, Flask and FastAPI. Rust, Go, Java, Kotlin, C# and C++ show none.
- **The IDEs overlap more than their names say.** CLion bundles the Rust
  plugin and the Python plugin whole.

So "covering the IDEs" is two kinds of work. A **common layer**, built once
and for every language, and a **language pack** per language, which is small
where an open server, debug adapter and test runner exist. And as M9 found
for Rust: the IDEs' language support runs on JetBrains' own engines, not on
LSP or DAP, so nothing is ported. Each feature is rebuilt on what WEEP's
servers and the language's own tools give, and what needs the engine is out.

### Rules of admission

A feature from an IDE comes in when it passes all of these.

1. **Fleet first.** Where Fleet 1.48 has the feature, the form, the action id
   or the settings key, WEEP takes Fleet's. That reaches further than phase 1
   used: Fleet names `python.*`, `go.*`, `java.*`, `nodejs.*`, `php.*`,
   `dotnet.*`, `lsp.clangd.*`, `toolchains`, `docker/*` and 26 `dotnet/*`
   actions (`tools/fleet-probe/out/`). Only what Fleet lacks is WEEP's own,
   under `weep/` and `weep.`.
2. **Common before particular.** A tool every IDE has is built once, without
   a language's name in it. A pack supplies data to it.
3. **Open data only.** It is built on LSP, DAP, or the language's own tools
   (the test runner's machine output, the build tool's metadata). What needs
   a JetBrains engine is out, and the pack's document says so.
4. **Quiet until needed.** Nothing of a language shows (no tool, menu row,
   status bar item, settings page or gutter mark) until the workspace holds a
   file of it. No server starts before Smart Mode is on, no other process
   before the user asks, nothing goes to the network unless a `weep.` key
   turns it on, and WEEP downloads no server or adapter by itself: it finds
   what is installed and says what is missing. Beside the line that installs
   it, WEEP may offer to run that install into a folder of its own; it does
   so only on the user's click, once per server, and never updates one
   unasked (decided 2026-12-02, for the web servers, which no machine has by
   default). Where no package manager installs a tool, the offer may fetch
   one release archive the source pins, checked against its size and SHA-256
   before it is unpacked into that folder, on the click alone and never
   updated: a newer one comes with a newer WEEP (2026-12-08, vscode-js-debug
   for the web pack, `docs/web.md`). A key that turns on the network is read
   from the user's own settings, never from a workspace's own settings file
   (`.weep/settings.json` or `.fleet/settings.json`), which a cloned repository brings.
5. **Fleet's forms, not the IDE's.** No project model: a folder is opened. No
   wizard and no tree of modal dialogs. What an IDE asks in a dialog is a
   JSON file in Fleet's format (as `run.json` is), a list in the Goto frame,
   a panel between lines, or a tool in a panel with Fleet's empty state. One
   Settings tool, a page per language only while that language is present.
6. **Behaviour from the probe, looks from Fleet.** A probe of an IDE says
   what a feature does: its defaults, its command lines, what is drawn where.
   Its sizes, colours, words and pictures are not taken. The surface is made
   of pieces already measured against Fleet, and each new constant is listed
   as an estimate in `docs/fleet-probe.md`.
7. **Both skins**, as now.
8. **Packs are plugins.** A pack is data wherever it can be, so a language
   is not a milestone of new app code, and where it needs code, that code is
   a WebAssembly component with only the capabilities its manifest names.
   The built-in packs are bundled packs in the same format a third party
   writes; a pack fills the slots the common tools already have and never
   paints. Only the user's own settings enable a pack, never a workspace's.
   (Until 2026-12-19 this rule read "No plugin system. Packs are built in";
   the owner changed it that day. The plan and its steps: `docs/plugins.md`.)

### What the IDEs share, and its form in WEEP

The platform's concepts, each with the Fleet form that carries it. "Have"
means built; "Rust" means built for Rust alone and to be made common.

| In every IDE | Fleet's form in WEEP | Status |
| --- | --- | --- |
| Tool windows on three sides | Panels as islands with tool tabs and the `+` chooser | Have |
| Project view | Files | Have |
| Search Everywhere (files, symbols, actions, text) | Goto with its four tabs | Have, with run configurations, Git's branches and commits, snapshots and snippets as groups (M12) |
| Find in Files | Text Search, the Search tool | Have |
| Commit, the Git log, annotate, diff | Git, History, blame, Changed Files | Have, with branches and the three-way merge (M10); stash left (Fleet has no form for it) |
| Run configurations, the run widget, gutter run icons | `run.json` (`.weep/run.json` over `.fleet/run.json`), Run & Debug, the gutter | Have; types beyond `command` and `cargo` come with their packs |
| The debugger's tool window | Debug, Breakpoints, Debugger Console over DAP | Have |
| Inspections and Alt+Enter | Diagnostics in the problems widget, quick fixes | Have |
| Completion, parameter info, quick documentation, inlay hints, code vision | Smart Mode over LSP | Have |
| Navigation bar | The status bar's symbol crumbs | Have |
| Status bar: position, line ending, encoding, branch, read-only, indent | The status bar | Have but the read-only mark; the indent to check |
| Status bar, per language: the toolchain, the checker | The linter's item, the toolchain's item | Have, as slots a language's row fills (M12); Rust fills them |
| Code vision: the author from VCS | An entry in the code vision row, from blame | Have (M12; `weep.editor.showCodeAuthor`, off by default) |
| The test runner's tree | The Tests tool | Have, common (M12); libtest, and since the web pack Vitest, Jest, Mocha and node:test through reporters of WEEP's own (`docs/web.md`) |
| Coverage | The Coverage tool, gutter stripes | Have, common (M12); cargo's, and the web test runners' own as lcov through npm's build tool (the web pack); since then pytest-cov and `coverage`, Go's `-coverprofile`, coverlet, and JaCoCo through Gradle and Maven (the Java and Kotlin pack) |
| The build tool's window (Cargo, Gradle, Maven, npm, CMake) | The Cargo tool | Have, common (M12); cargo and npm's kind of project (the web pack), then CMake, `pyproject.toml`, Go's modules, .NET's solutions and projects (the C# and F# pack's rung 5) and Gradle and Maven (the Java and Kotlin pack's rung 5, two build tools on one language's row), the tab named by the build tools present ("Cargo", "npm", "Cargo and npm"); the ids still name cargo |
| Help in the dependency manifest | `Cargo.toml` and `package.json` help | Have, common (M12); crates.io and, since the web pack, npm's public registry, then PyPI, Go's proxy, nuget.org (`weep.nuget.registryLookups`) and Maven Central for `pom.xml`, Gradle's scripts and version catalogs (`weep.maven.registryLookups`), each behind its own `weep.` key |
| Hierarchy | The Hierarchy tool: calls and types | Have (M12); the type half answered by JDT LS, clangd, gopls, roslyn-ls and csharp-ls, its upper half alone by the Kotlin server on a folder with no build file (2026-12-24, M12's section); none from rust-analyzer, vtsls or basedpyright |
| SDK, interpreter or toolchain chooser | Fleet's `toolchains`, `select-toolchain`, `python.interpreters`, `nodejs.interpreters`, `java.runtimes` | Rust (M10: `weep-toolchain`'s kinds, the selector), Node.js (the web pack, with `nodejs.interpreters`) Python (the Python pack, with `python.interpreters`), the .NET SDK (the C# and F# pack), the Go SDK (the Go pack, with `go.roots`) and the JDK (the Java and Kotlin pack, with `java.runtimes` and Fleet's `choose-jdk`) |
| Problems for the whole project | A Problems tool beside the per-file widget | Have (M12) |
| Structure | Fleet's Symbols tool (`show-file-symbols` is the popup) | Have (M12) |
| Bookmarks | A Bookmarks tool, gutter marks | Have (M12; mnemonics and lists 2026-12-24) |
| TODO | A TODO tool on Text Search's engine | Have (M12) |
| Recent locations | Beside `goto/recent-file` | Have (M12) |
| Local history | The Snapshots tool (WEEP's own design: Fleet's is unreachable) | Have |
| Live and postfix templates | Fleet's `insert-snippet`, snippets in completion, `weep/insert-live-template` | Have; postfix templates as far as the server sends them |
| Refactor This | The editor menu's Refactor rows, from the server's code actions | Have, as far as each server goes |
| Database tools and the data grid | None | Missing (its own milestone) |
| Services (running things, Docker, databases, servers in one tree) | Fleet's `docker/*` ids: the Docker tool, its three run types, Dockerfiles and Compose files (`docs/docker.md`); the Database tool; runs in run tabs | Docker: have (2026-12-27); one tree over them all: missing |
| The HTTP client | None; WEEP's own `weep.http` run type, a request file's run icons, the run tool's tab (`docs/http.md`) | Have (2026-12-24): requests, environments, the response as text and as a coloured document, editing help; no scripts, cookies or history |
| The IntelliJ keymap | Fleet's `intellij` preset | Have; WEEP's own actions take IntelliJ's default chords in that preset |

Left out of the common layer for good: Settings Sync, remote development,
the AI plugins, the issue-tracker tasks, diagrams, localisation, and the
plugin marketplace.

### A language pack

A pack is a ladder. A language is useful from the first rung and each rung
stands on the one below.

| Rung | What | From |
| --- | --- | --- |
| 0 Text | Highlighting on Fleet's `textAttributes` keys, folds, symbols, brackets, indent, comment marks | A tree-sitter grammar and its queries |
| 1 Smart | Diagnostics, completion, navigation, rename, formatting, hints | The language's server or servers, their settings under Fleet's keys |
| 2 Run | `run.json` types, gutter run icons, the toolchain or interpreter | The language's own tools |
| 3 Test | The Tests tool | The test runner's machine output |
| 4 Debug | Breakpoints, stepping, values | A DAP adapter |
| 5 Build | The build tool's tree, help in the manifest | The build tool's metadata, the registry's index |
| 6 The IDE's own | What that IDE adds beyond the above, sorted into tiers as RustRover's was | A probe of the IDE |

Rust stands on rung 6 (M7 to M9). JavaScript, TypeScript and their JSX
forms on rung 5 (M11's proof, then the web pack's steps 2 to 6, 2026-12-08;
the IDE's own tier is the frameworks, step 7, built 2026-12-09). HTML, CSS,
SCSS, Less and JSON on rung 1 (the web pack's step 3); Vue, Svelte and Astro
on rung 1 through their servers, with Tailwind's beside the host languages
(step 7); TOML and Markdown on rung 0. Python on rung 5 (the Python pack,
`docs/python.md`, closed on Linux 2026-12-22). Go on rung 5 (the Go pack,
`docs/go.md`, 2026-12-22; rung 6, GoLand's own, is candidates only). C# and
F# on rung 6 (`docs/csharp.md`; the debugger, the build tool and Rider's own
2026-12-22, seen on Linux only). Java and Kotlin on rung 5 (the Java and
Kotlin pack, `docs/java.md`, 2026-12-22, on Linux; Kotlin without a debugger;
rung 6, IDEA's own, is candidates only). C and C++ on rung 5: clangd, then
CMake as the build tool, its targets run and debugged, GoogleTest, Catch2
and CTest in the Tests tool (rungs 0, 1 and 4 a contribution, 2026-12-10;
2, 3 and 5 the `cc` lane, 2026-12-14; not a pack: see "The packs" below
and `docs/c-cpp.md`).
jig's command files on rung 1 through `jig --lsp` (2026-12-13, not a pack
either: see "The packs" below).

The servers and adapters below are from general knowledge, not from a check
on this machine, except where the platform diff found the IDE itself running
one (Python's servers and debugpy, the TypeScript server, Tailwind, Vue). Each pack starts by checking them against what is
installed, as `docs/rust-tools.md` required for rust-analyzer's requests.

| IDE | Languages | Server, adapter, tests, build (to verify) | Out |
| --- | --- | --- | --- |
| RustRover | Rust | rust-analyzer, lldb-dap, libtest and nextest, cargo | Done (M9); its "out by design" list stands |
| CLion | C, C++ | clangd (Fleet's and CLion's own choice), lldb-dap as now or gdb's DAP, CTest and GoogleTest, CMake's file API and `compile_commands.json` | Embedded boards, the serial monitor, Unreal |
| GoLand | Go | gopls, `dlv dap`, `go test -json`, `go.mod` | Terraform until asked for |
| PyCharm, DataSpell | Python | A type-checking server and Ruff (PyCharm itself offers Pyright, Pyrefly, ty and Zuban; the pack picks), debugpy, pytest, `pyproject.toml` with uv, Poetry and pipenv environments | Django and the other frameworks; R; Jupyter notebooks are their own decision |
| WebStorm | JavaScript, TypeScript, HTML, CSS, then Vue and the rest | The TypeScript server, the HTML, CSS and ESLint servers, Prettier, the JavaScript debugger's DAP, Vitest and Jest, `package.json` scripts | Framework-specific tooling beyond what the servers give; Figma, live edit |
| IntelliJ IDEA | Java, Kotlin | Eclipse JDT LS with Microsoft's java-debug inside it, JetBrains' `kotlin-lsp`, Gradle's test tasks and Maven's Surefire, Gradle and Maven (checked and built: `docs/java.md`) | Spring, Jakarta EE, Hibernate, the decompiler, Android |
| Rider | C#, F# | A Roslyn server, netcoredbg, `dotnet test`, the solution and project files | Unity, Unreal, Godot, XAML preview, dotTrace, dotMemory, dotCover |
| PhpStorm, RubyMine | PHP, Ruby | Not installed or probed yet | To decide after a probe |
| DataGrip | SQL and the databases themselves | No server gives this: drivers, an explorer, a console and a data grid of WEEP's own | Cloud explorers, big-data tools |
| MPS, Android Studio | | | Out: a projectional editor, and an emulator with a layout designer |

### Milestones

Sizes as above. M10 is done and M11 is built (the Rust tools' seams cut
2026-12-05, as lookups by the table's names; what each hands back is still
Rust's shape, below). M12 is built (2026-12-07, on Linux; its closing
look and quiet test are recorded in its section, with what Windows and
macOS found the same day). The
database tools needed neither and ran beside them (closed 2026-12-06,
`docs/databases.md`); the other packs follow M12, in the order below. The
web pack's steps 2 to 6 were built after M12 (2026-12-08 and 09,
`docs/web.md`). On 2026-12-22 the Python pack was closed, the Go pack built
to rung 5, the C# and F# pack built from its debugger to rung 6 and the
database tools given TLS, SSH tunnels and their step 17, and the Java and
Kotlin pack probed, planned and built to rung 5 ("The packs", below). The
order's seven packs are so each built to rung 5 or beyond on Linux. Next:
the owner's open choices of the day's packs (`docs/java.md`,
`docs/csharp.md` and `docs/go.md`, each "For the owner"), their checks on
macOS and Windows (`docs/platform-checks.md`), then what is left of
Services (one tree over them) and the packs' rung 6 items. M13, the terminal's program status and safe
closing, was built outside that order (2026-12-23).

On 2026-12-24 seven lanes were built and joined (`int/2026-12-24`): M13
looked at on Linux (its section), the HTTP client (`docs/http.md`), Helix
mode (`docs/helix.md`, at the owner's ask), Bookmarks' mnemonics and lists
(M12's section), and the leftovers of the Python, Go and Java and Kotlin
packs (each pack's document, its dated section). The joined tree: every
test of the workspace passes on Linux, it type-checks for Windows
(`tools/windows/cross.sh check`, which finds MinGW's pthreads include
for `aws-lc-sys` itself since), and its quiet test against the base
(61 scenes, both builds under `strace`) starts no program the base does
not; of 458 shots 383 are equal, the others the new Settings rows, the
Plugins tab's count, the bookmarks scene itself, fixture names, carets and
timing. That run also showed, on both builds, a dropped tool tab's fill
painted late (focused or plain from run to run; `tab-drag`): settled the
same day, next paragraph. Nothing of the day has run on macOS or Windows.

The lane `tab-fill` (2026-12-24): a tab row reads its focus from the last
drawn frame, and nothing drew another when the focus moved with the layout.
The row whose active tab holds the focus is now asked directly
(`tiling::row_holds_focus`), and a frame follows a moved focus and the first
motion after a drag (the `+` left hovered). A changed text size also draws
once more: the corner's badge and the scroll bar's top kept the old line
height after a zoom step until something else repainted. Helix mode's
key hints keep clear of a toast, and a run tab's cut command line has its
whole in a tooltip (`docs/fleet-probe.md`, "Late frames").

A second round of six lanes was joined the same day: `clippy-wine` (no
compiler warning on Linux or in the Windows cross check, the libraries'
tests under Wine), `tab-fill` (above), `hierarchy` (M12's section), `http-2`
(`docs/http.md`), `helix-2` (`docs/helix.md`) and `dotnet-left`
(`docs/csharp.md`). The joined tree: every test of the workspace passes on
Linux, clippy has no warning there, it type-checks for Windows. Its quiet test
against the first join (61 scenes, both builds under `strace`): both start the
same programs; of 469 shots 403 are equal. The others, of which one of each
kind was opened but for the `helix` scene's: tab fills and the badge now
right, Helix mode's new Settings rows, the `helix` scene itself, fixture
names, carets, the language server's timing.
Seen there, in both builds: a tab row that gets narrower (a panel opened by a
drag) did not bring its selected tab back into view. Fleet's does, at once and
with any change of the width; every row does since the lane `tab-reveal`
(2026-12-25; `docs/fleet-probe.md`, "A tab row that changes its width").
Nothing of it has run on macOS or Windows.

Both rounds were then read by four reviewers (the HTTP client, the common app
code, the language packs, Helix mode): 40 findings, fixed by the lanes
`bookmark-fixes`, `pack-fixes`, `helix-fixes` (`docs/helix.md`) and
`http-fixes` (`docs/http.md`), joined the same day with `csharp-marks`
(`docs/csharp.md`, "The inheritance marks"). Found while joining: a jump that
opened a file and then moved the caret of whichever editor was active, another
file's when this one could not be read; they go through one helper now
(`Workspace::open_at`). The joined tree: 3876 tests pass on Linux, clippy has
no warning, it type-checks for Windows. Its quiet test against the second join:
the same programs started, 438 of 469 shots equal. The seven largest
differences were opened: the language server's and the shell's timing, a
`Cargo.lock` made sooner or later, fixture names. One, a terminal's typed line
seen half done, did not come back in four more runs. The other 24 were judged
by their size and place alone.

Then `csharp-watch` (`docs/csharp.md`, "The files roslyn-ls watches"): the
files a server watches, told by WEEP. The joined tree again: 3883 tests pass,
it type-checks for Windows, the same programs started, 427 of 469 shots equal;
the three largest differences were opened. One led to an old flaw, mended and
seen in both builds with a server that answers late: a completion list opened
in a split the caret had left, since losing the focus closed an open list but
not one still on its way (`SmartState::away`; parameter info too).
`jdt-go-watch` after it: JDT LS and gopls told of files the same way
(`docs/java.md`, "The files JDT LS is told of"; `docs/go.md`, "The files
gopls is told of").

#### M10 Close the Fleet base (M; built and measured 2026-12-02 on Linux, macOS and Windows unseen)

JetBrains stopped Fleet in December 2025, so 1.48 is the last version and a
running copy is the one thing that cannot be had again later. Before the
weight moved to phase 2, M10 measured the standing estimates against Fleet
and built the Fleet features phase 2 leans on. `docs/fleet-probe.md` holds
the record, one section per lane ("M10 pass: ..." for what was measured,
"M10 forms: ..." for what was rebuilt, "M10: every scene on the merged tree"
and "M10: a walk through the merged tree" for the two checks at the end).

**The method.** Fleet 1.48.261 runs headless on this Linux machine
(`tools/fleet-probe/xprobe.py`, `docs/probe-plan.md`, "Linux, headless"): on
an Xvfb display at 2 device px per logical px, offline, in a sandbox with a
scratch home, its Smart Mode for Rust working from the rust-analyzer in the
user's Fleet cache. The same driver plays the same scene on WEEP. So every
surface was seen in Fleet first, by the lane that then built or corrected it.
Not reachable this way: Fleet's Rust debugger (its archive is not in the
cache, so the Mac passes stay M8's only Fleet source), Fleet's IntelliJ
backend (gone from JetBrains' servers), the AI surfaces (a login).

**What the passes settled.** Several features were first built from Fleet's
data files alone and then found in another form once Fleet was seen; each was
rebuilt to what was measured.

- The frame: Linux Fleet's right margin is 8 (Windows 6), its panel tabs keep
  their places whatever is selected, the popup shadow and the badge's place
  are measured. A zero-blur box shadow paints nothing under gpui's wgpu and
  Direct3D shaders, so no focus ring had ever shown on Linux or Windows:
  every ring is now a border element (`dialog::focus_ring`) on Fleet's pixels.
- The editor (M2): the Outline and VerticalThin carets, the smooth caret, the
  caret's scroll margins, Page Up and Down moving the caret, the wrapped
  line's wash and the badge's cut-out, the find bar's scroll inset and its
  reopening rule, no "in selection" toggle (a multi-line selection seeds the
  query with its first line), occurrence boxes on code identifiers only.
- The workbench (M3, M6): Fleet's confirm dialog with "Do not ask again", a
  folder's Delete asking, toasts and the Notifications popup with its cards'
  time, unread dot and fade, the bell's badge; Goto taking `:line`; the panel
  Search tool rebuilt (one field, the Replace row, Scope and File Mask, Group
  By, the query as the tab's title, its history); the empty pane's tiles; the
  startup page with `showEmptyStateOnLastClosedWindow` and
  `restoreWorkspacesOnStartup`; the Settings tool's workspace scope, a
  workspace's `.fleet/settings.json` overriding the user's for every key; the
  problem hover card, the problems widget's sort menu and expanded card, the
  quick-fix popup with its preview (`show-quick-fixes-preview`).
- Git (M4): a conflicted file as Fleet's three panes whatever
  `git.enable3WayDiffView` says, the result an editor on a document of the
  merge, "Mark Resolved", the Accept menus, the tag reading "Merging" or
  "Rebasing <branch>", Continue, Skip and Abort in the Git tool, the Accept
  chips on marker lines in an ordinary editor; "Create branch and checkout";
  a change's "»" reverting it in the document; rounded washes with word
  highlights; the options menu (group by directory, Amend Commit); Unsynced
  commits with an upstream; the per-change checkbox, the fold's wave and the
  push and revert dialogs' words confirmed; History's chips as filter menus, blame
  as a column as wide as its text with short dates and a bar fading with
  age, the main menu's Git rows (Sync, Fetch and Create Git Repository...
  built; Compare and Clone greyed).
- The terminal (M5): its search bar's size and first-match rule, the caret's
  blink, the tab's tooltip, pixel scrolling at 30 px a notch.
- Smart Mode (M7): the Jump to card, declaration on a declaration, the code
  vision rule, inlay hints in Fleet's pixels with the caret before each, the
  inline rename edited in the text with its pill (`weep_text::Rename`), run
  icons at tests confirmed as they were.
- The file states Fleet draws in place of banners: a struck-through tab for a
  file gone from disk, the read-only card, the big-file empty state.

**The features built.**

- `insert-snippet`: Fleet has no list and no user file. The action and Tab
  expand the prefix at the caret, snippets are rows of the completion popup,
  and a session frames its tabstops (`weep_text::Session`); rust-analyzer's
  snippet completions run one too. WEEP's own list is
  `weep/insert-live-template`, and it reads a user's `snippets/` folder.
- `toolchains` and `select-toolchain`: Fleet 1.48 lists toolchains for
  Node.js and TypeScript only, so the Rust row is WEEP's own in that form
  (the status item, the "Toolchains" selector, the Settings section).
  `weep-toolchain` holds the kinds and one resolver through which
  rust-analyzer, runs, tests, the Cargo tool, coverage and the debugger's
  build start. The choice is written to the workspace's settings file; Fleet
  keeps it in a store WEEP does not have.
- The Snapshots tool: Fleet's cannot be reached in 1.48, so WEEP's is its own
  design on the History tool's rows (`weep-history`: the whole workspace,
  restore through the editor as one undo step, delete).
- The `banner.*` bands as Fleet's component, shown on the devkit Gallery
  tool's page: no Fleet surface WEEP has uses one.
- M9's surfaces in the light theme, both skins: a warning's line-end note and
  the debugger tools' tints fixed. The cargo feature keys are now per
  workspace. The 19 theme keys WEEP read and the bundled themes lacked are
  generated from Fleet's.

**How it ended.** All 43 scenes were run on the merged tree: the M10 and M2
editor scenes pass `compare.py`; the older Windows and Mac scenes that still
fail do so on recorded form differences or on steps written for another
platform. A walk through the merged program fixed nine defects where lanes
met (a menu that swallowed every key after Escape, a per-change checkbox that
staged a whole file) and listed the rest. A fixes lane then closed that list
(Settings in a narrow pane, the Notifications popup's closing, a document
dirty only while its text differs from the saved one), and "Mark Resolved"
was brought to Fleet's one rule, read off the git index for every kind of
conflict: the result is written only when it is no longer the base's text,
else the file is staged as it stands. The branch tag's menu has Fleet's form
(branches by last checkout, a "⋮" per row, "Remote Branches" with a search
field). `coverage.py`: 166 of 203 bound
actions, 239 of 684 colour keys, 54 of 157 text attributes, 111 of 430
settings keys.

**Departures kept, each recorded where it is made.** Ctrl+N with no snippet
prefix is New File (Fleet does nothing); closing a tab with unsaved changes
asks (Fleet closes and lets autosave write); the toolchain choice is written
to settings; "Open..." (and `open`, Ctrl+O, in a workspace too) and "Add Rust
Toolchain..." are path prompts (no file chooser; `open`'s completes the path);
the Plugins tab lists the installed packs only (Fleet's is also a marketplace,
which WEEP does not build; its switch, Install from Disk... and a change that
waits for the next start are WEEP's, `docs/plugins.md`, step 4); Goto's
`file:line:column` goes to that line and column (Fleet takes the last number
as the line); a `dependsOn` chain ends at a step that exits non-zero,
cannot start or is ended by a signal, and the run tab says which step, how,
and what did not run (Fleet runs the next step whatever the exit code; the
user's decision, `docs/fleet-probe.md`, "Leftover gaps: run-gaps").

**Left.** macOS and Windows: nothing of M10 has been seen there, and the
values measured on Linux alone are marked as such. A client-side caption on
Linux (Fleet draws three round buttons and a border; what it takes is
written up in `docs/fleet-probe.md`, "M10 forms: editor-probe"). The usages
panel's "open in tool" mark, the problems badge's stacked form,
`rename.autoRenameOnTyping`, Fleet's frozen wrap during a rename, the conflict
result as an editor in the tui skin, a Compare tool (the Compare rows and
Clone... are greyed), the scroll-to-bottom button Fleet does not show, the soft wrap's
continuation indent (its break is Fleet's; Markdown wraps always, as Fleet's does:
`docs/fleet-probe.md`, "Leftover gaps: editor-gaps"), the Search tool's match fill (`#6C4B18`, no key gives it), and
the open list of the walk. M8's estimates wait for a Fleet debugger.

**Ported after M10.** The Markdown preview beside a `.md` file's editor, in
Fleet's three layouts (right, below, alone) with its layout button and
`toggle-split-preview`, and Fleet's five `markdown/*` edits as Fleet makes
them (`docs/fleet-probe.md`, "Ported leftovers: markdown-port"); the page
itself stays an estimate, since Fleet's JCEF never painted on the probe's display. Seen
since in the light and `dark_purple` themes, at zoom 0.8 and 1.5, in a split and a second
window, its images, lines and Below layout fixed (`docs/fleet-probe.md`, "Leftover gaps:
editor-gaps").

#### M11 The language seam (L; built 2026-12-03, the tools' seams 2026-12-05 on Linux; built and tested on macOS and Windows 2026-12-05)

WEEP knows one server, one adapter, one test runner and one build tool, each
by name. This milestone makes the place a second one goes, with nothing new
on the screen.

- A language table in a gpui-free crate: names and file patterns, grammar and
  queries, comment marks, servers, adapter, test runner, build tool,
  manifest, toolchain kinds, `run.json` types. Rust is its first row, moved
  in with no change of behaviour.
- More than one server on a file (a type checker and a linter), their
  answers merged; a server per workspace root.
- The seams M9 left Rust-shaped (`rust_tools.rs`, `weep-cargo`,
  `weep-crates`, `weep-run::testing`) behind what the common tools ask for:
  a test protocol, a build tool, a manifest.
- A missing server or adapter: what was looked for, where, and the line that
  installs it, with an offer to run that line into WEEP's own folder.
  Nothing downloaded unasked.
- The table of WEEP's own ids moves out of `docs/rust-tools.md` into a
  document of its own.
- Proof: TypeScript and JavaScript to rungs 0 and 1, with a TypeScript
  server (chosen per project, see the web pack) and ESLint together on one
  file. It is the first step of the web
  pack, the second priority, and it tries the seam where it is hardest: two
  servers on a file. The adapter's side of the seam is not proved here; the
  web pack's debugger does that.

**Built** (2026-12-03, branch `m11`; `docs/fleet-probe.md`, "M11").

- The table is `crates/weep-lang`, with no dependency: a row per language
  and a row per server. Rust is the first row and behaves as before (seen
  with the real rust-analyzer: diagnostics with their related labels,
  inlay hints, code vision, run icons, the linter's item, quick fixes with
  the preview, completion typed and asked for). `weep-syntax` takes a
  file's grammar, name and comment marks from it, `weep-lsp` a file's
  language id and a server's lookup, settings and install line, the app
  which servers a file gets.
- Several servers on a file (`workspace/smart.rs`): each of the language's
  rows is started in its root (a row says whether that is the workspace or
  the outermost folder with one of its markers, tested; every row so far
  says the workspace) and looked up there, its toolchain the one chosen
  for the deepest root holding it (tested in `weep-lsp`'s `servers.rs`),
  all are told the text, a request goes to the first
  that answers its method, diagnostics and their related spans' labels
  are kept per server by the document and shown together in document
  order, code actions are asked of every
  server that offers them and applied through the one that offered each
  (quick fixes before the other kinds when several answer; of several,
  those in after 1.5 s are shown without the rest, and a later answer is
  dropped, tested). A server that
  exits keeps its place in the list, so a reply's index still names it.
  A server that publishes nothing by itself is asked
  (`textDocument/diagnostic`, `weep_lsp::pull`): ESLint's does.
- A missing server: one notification with what was looked for and where
  and the row's install line; where the row names a package manager that
  installs into a folder and it is on `PATH`, a link, "Install into WEEP's
  folder", runs it into `servers/<id>` in WEEP's config folder on the
  click and starts the server for the open files. A linter's row may say
  it runs only where the project has its configuration
  (`Server::needs_marker`), so ESLint is neither started nor missed
  elsewhere. A TypeScript server's own download of `@types` packages is
  off unless `weep.typescript.disableAutomaticTypeAcquisition` is false.
- The ids table is `docs/weep-ids.md`.
- The tools' seams (2026-12-05; decided to cut now, before the second
  user). The fields of a row are read: `crates/weep/src/pack.rs` is the one
  place where `test_runner`, `build_tool`, `manifests`, `adapter`,
  `run_types` and `toolchain` reach code, each name looked up in the crate
  that implements it, as a toolchain kind already was in `weep-toolchain`:
  `weep_run::testing::runner` (a `Runner`: is this command a test run, the
  command the tool starts for it, what the machine offers, the plan that
  reads the run, the configuration that debugs one test),
  `weep_cargo::build_tool` (a `BuildTool`: the packages, a build's
  machine-read messages, coverage), `weep_crates::help` (manifest help),
  `weep_run::cargo::debug_build` (the build before a debug session) and
  `weep_dap::find_adapter`. So the Tests tool follows a configuration with
  the runner of its type's language (a `command` row is asked of each
  runner), the build tool's tool reads the build tool whose manifest is at
  the root, manifest help goes to a file some row calls a manifest, a run
  tab asks a type's build tool for its messages, the debugger takes the
  adapter of the type's language (LLDB's for a `command` row and an
  attach, as the adapter for a program of no known language) and builds
  first where the type's build tool says so, the Run & Debug popup's
  Debug button and a configuration's icon come from the type's row, and
  the toolchain kinds are the ones rows name. No tool names libtest,
  cargo or lldb-dap to find them. Rule 4: Tests, Coverage and the build
  tool's tool are in the `+` chooser and Goto's Tools only where the
  workspace holds a file (or a manifest) of a language that has the rung;
  the debugger's tools and Call Hierarchy need no language and stay.
  Deliberately thin: Rust's are the only implementations, and what each
  hands back keeps its own shape (libtest's plan and events, cargo's
  packages, targets and features, crates.io's survey), drawn by the same
  files as before (`test_tool.rs`, `cargo_tool.rs`, `workspace/cargo.rs`,
  `workspace/manifest.rs`). Making those shapes common is M12's, with the
  second user in hand. Seen (`xprobe.py`, release build, scratch profile):
  on a Rust fixture the Cargo tool with the package's four targets, a
  `cargo test --lib` row run in the Tests tool through the helper (2
  passed, 1 ignored, the tree), a `cargo` row debugged (the build with its
  JSON messages, then lldb-dap's line, the Debug tool opened), the
  toolchain's item, and in a folder with a `Cargo.toml` the version hints
  and crate names' completion; in a folder with Markdown, TypeScript and a
  `package.json` and no Rust file, Goto's Tools without Cargo and
  Coverage, no toolchain item and no child process of WEEP's. The `+`
  chooser reads the same list, seen on 2026-12-05 in both skins: without
  the three on a web fixture, with them on a Rust one and, within 4 s of
  the start, on one whose only Rust package is in a subfolder.
- The proof: JavaScript (with JSX), TypeScript and TSX at rung 0 (the
  grammars' highlighting on Fleet's keys, folds, the outline's symbols,
  comment marks, fences in the Markdown preview) and rung 1 with vtsls
  (else typescript-language-server) and ESLint's server on one file. Tested
  against the real servers (`weep-lsp`'s `web.rs`) and seen in the app: a
  checked `.js` file with the type server's error and ESLint's two, one
  popup with both servers' fixes, ESLint's fix applied through its own
  command.
- The web languages' file icons and `complete-statement` (2026-12-05):
  WEEP's own outline monograms "JS" and "TS" and an atom for `.jsx` and
  `.tsx`, as Fleet's tiles and atom are, chosen by the file's row in the
  table; in the tui skin `▲` yellow and blue and `⊛`. `complete-statement`
  takes Rust's form with the web languages' words: the `;`, the `,` of a
  list's item, a block head's body (`if`, `for`, `function`, `class`, a
  method in a class body, ...), statements over several lines; a line of
  JSX only opens the line below (`weep-syntax`'s `complete.rs`, tested).
  Both seen in the app in both skins.

**Left.**

- Of the tools' seams. Where the web pack will bend them: a row has one
  `test_runner`, and JavaScript has three (`jest`, `vitest`, `mocha`, each
  its own `run.json` type), so the runner must hang on the type, not the
  language; a `Runner`'s plan, parser and events are libtest's (packages
  and binaries in the tree's upper levels, `Setup`'s helper and triple),
  and a second runner makes them an enum or a trait; `BuildTool::load`
  gives cargo's `Workspace` (target kinds, features), where `package.json`
  has scripts and no features; one build tool a workspace root, where a
  repository may hold a `Cargo.toml` and a `package.json`; manifest help's
  survey and completion are called in `weep-crates` directly, with the
  crates.io registry in the workspace's state. Still Rust's by name: the
  run icons of a source file (`run_icons.rs` reads rust-analyzer's
  `experimental/runnables`, behind the server row's `rust_analyzer` flag),
  the Cargo tool's own words and its `rust-analyzer.cargo.features` keys,
  the file and field names `rust_tools`, the Settings page's "Rust"
  toolchain row, and `weep.tests.runner`'s values. Not gated by presence:
  the actions of the three tools in Goto's Actions and the keymap
  (`weep/tests/*`, `weep/cargo/*`, `weep/coverage/*`), which still answer
  in a workspace with no Rust file.
  **Settled** by M12 and the web pack (2026-12-08, `docs/web.md`): the
  runner hangs on the type (`vitest`, `jest`, `mocha`, and `node` with
  `--test`, beside `cargo`); the plan, reader and events are neutral, and
  four web runners use them, with a failure event and the source-file
  questions added; `package.json` is a `Project` of scripts beside cargo's
  packages; a repository with both manifests shows both projects under one
  tab, "Cargo and npm"; manifest help is called through
  `Helper::survey_at`/`complete_at`, each registry inside its helper; a
  source file's run icons come from the runner seam where no server gives
  them (`run_icons.rs`'s `source_rows`); the actions are gated by presence
  (M12). Still Rust's by name: the files and fields named `rust_tools` and
  `cargo`, the ids, and `weep.tests.runner`'s values (libtest's alone).
- The quiet test, run as scenes on 2026-12-05 (`tools/fleet-probe/quiet.py`;
  `docs/fleet-probe.md`, "M11's end"): every scene on the tree and on the
  commit before that day's lanes, 311 shots each, the same `compare.py`
  verdict on all and the same as M10's table but `light`'s four, whose
  scan now crosses text that inlay hints lengthen (older than M11's end; the
  scan is to move). Under an execve trace neither build starts `node`, a
  TypeScript server or ESLint on the Fleet fixture. Left: Fleet's shots are
  M10's, not taken again.
- With the build tool read at the root only, a workspace whose Cargo
  package sits in a subfolder offers the Cargo tool (the language is
  present) and the tool shows its empty state.
- A server's root other than the workspace's (`Roots::Marker`) is tested
  and used by no row (rust-analyzer keeps one server per workspace).
- A second server's formatting is never asked for (the on-save pipeline
  is the web pack's step 2; **settled** 2026-12-08: Reformat Code and a
  save run the reformat's steps, the first server that formats, then
  Stylelint, ESLint's fix-all action through its own server and Prettier,
  `docs/web.md`, step 2). The labels per server and the code actions'
  wait were seen on 2026-12-05 (the type server's related label beside
  ESLint's problems; with a stand-in linter that never answers, the popup
  between 1.5 and 2.0 s with the other server's fixes). Seen then and not
  settled: the problem hover card stays beside an open quick fixes popup,
  and a two-row popup's preview is cut to its width.
- The web languages have no `weep-toolchain` kind (Node is the web pack's
  step 4; **settled** 2026-12-08: `weep_toolchain::node`, the four web rows
  naming the kind `node`, `docs/web.md`). TypeScript's version is whatever
  the server finds. Their `complete-statement` always ends a statement
  with `;`, whatever the project's style.
- macOS and Windows unseen; on Windows npm is `npm.cmd`, which the install
  finds on `PATH` but has not run. (The web pack ran nothing there either.)

What an older branch showed (`roadmap-leftovers`, `de958dc`, built before
this milestone was written and not merged; looked at again 2026-12-02). It
ran eight servers from a table in `weep_lsp::servers`: rust-analyzer,
`vscode-json-language-server --stdio`, `taplo lsp stdio`, `marksman server`,
clangd, gopls, `basedpyright-langserver` else `pyright-langserver --stdio`,
and `typescript-language-server --stdio`, each tested against the real
server. Taken from it: `Client::provides` and `client::advertises` (a
request goes only to a server whose capabilities or a later
`client/registerCapability` say it answers; registrations are kept by id),
and `workspace/workspaceFolders` answered with the folders `initialize`
sent. Worth taking when the table is built: a server per row and root, the
root being the outermost folder in the workspace holding one of the row's
markers (`Cargo.toml`, `go.mod`, `tsconfig.json`), else the workspace, so a
Cargo workspace keeps one rust-analyzer and a Go module in a subfolder gets
its own gopls; a file outside the workspace going to a running server of
its row; a server's own section answered as `{}` rather than `null` when
the user set nothing (gopls and pyright want an object; pyright also asks
for basedpyright's sections); rust-analyzer's experimental client
capabilities sent to it alone; the JSON server advertising no formatting
unless `initializationOptions.provideFormatter` is set, and gopls sending
no semantic tokens unless `semanticTokens` is on. To avoid: one server per
file (the first row matching wins), per-server behaviour as `match` on the
server's name instead of fields of the row, servers looked up on `PATH`
beside `weep-toolchain`'s resolver, settings under `weep.lsp.<section>.*`
where Fleet has keys (`lsp.clangd.arguments`, `python.*`, `go.*`), and a
missing server shown as a "not installed" line in the lightning's tooltip
where Fleet's form is a notification with actions and rule 4 wants the
install line.

#### M12 The common tools (L)

The "Missing" and "Rust" rows of the table above that every pack will want:
Tests, Coverage and the build tool's tool made common; Problems for the
workspace; Structure; Bookmarks; TODO; type hierarchy and implementations
for any server; recent locations; the snapshots list; snippets; run
configurations and Git's commits and branches in Goto; the author as code
vision; the per-language slots in the language table (the build tool's tool,
the toolchain's and the checker's status bar items). The list is the
platform diff's; a live pass on two IDEs at once says what each does, so
that only what both do is taken as the platform's.

**Built 2026-12-07 on Linux**, in ten lanes at once, each in a worktree of
its own and merged after. The live pass ran RustRover 2026.3 and WebStorm
2026.3 side by side on all of it
(`../jetbrains-probe/platform/reports/01-common-tools-live.md`, 166 shots);
each lane took what both do and looked at Fleet first for a form. Ids are in
`docs/weep-ids.md` ("The common tools (M12)"), estimates in
`docs/fleet-probe.md` (a section per tool), the tui forms in
`docs/tui-skin.md`.

- **The Tests tool made common** (`weep_run::testing::runner`). A runner
  hangs on a `run.json` type, not on a language (`Language::test_runners`,
  Rust's `[("cargo", "libtest")]`), so a language may have several; a
  `command` row is still asked of each. What a runner hands back is a
  `Plan`, a `Reader`, neutral `TestEvent`s (suites, not binaries) and a
  `Dialect` (how a name splits into rows, what the two sides of a failed
  comparison are called, the benchmark unit); the tree's levels are the rows
  above a suite, the suite, the groups a name gives, the test.
  `test_tool.rs` names no runner. Rerun Failed is something a runner offers
  (in the live pass RustRover had it and `node:test` did not), and the
  button shows only then. A second runner in `weep-run`'s tests (a line
  protocol a shell script speaks) uses every part of the seam against a
  real process. `weep/tests/*` leave Goto's Actions and the keymap where no
  language present has a runner. One change it forced: output sent while a
  test runs is kept when the result brings none.
- **The build tool's tool, Coverage, manifest help and the three slots**
  (`weep_cargo::build`). A build tool reads a `Project`: a tree of `Node`s
  with what each starts, optional check boxes and presets, the settings
  keys its choices are written to, and a coverage run as per-line hits.
  Cargo's is one (`weep_cargo::project`), a scripts manifest in tests the
  second. Manifests are found below the root (the root's files and the
  file index, so not what git ignores), the shallowest first, skipping what
  a read project covers, eight per build tool; a package in a subfolder
  shows, and several projects each get a row. Manifest help is a `Helper`
  per build tool with its registry inside (`weep_crates::help`). The
  checker's status item is a `weep_lsp::checker::Checker` named by the
  row's new `checker` field; the toolchain's item and the Settings rows
  take their words from the kind. Neither IDE shows a toolchain item, so
  that one rests on Fleet's `toolchains` alone. `weep/cargo/*` (now
  `weep/build/*`),
  `weep/coverage/*` and `weep/linter/*` are gated by presence.
- **Problems for the workspace** (`problem_store.rs`, `problems_tool.rs`,
  `workspace/problems.rs`). One store: what servers publish for any file,
  open or not, by server; open documents' problems as the document has
  them; the last build's compiler messages; merged so that a problem shows
  once. Rows by file with the widget's tags as counts and filter (errors
  cannot be hidden, as in both IDEs), the widget's "Sort by". Fleet has no
  such tool. One list, not the IDEs' File and Project Errors tabs: the File
  tab is Fleet's widget; every severity a server sends is listed. The tool
  starts nothing.
- **Structure, as Fleet's Symbols tool** (`weep_syntax::outline`,
  `structure_tool.rs`). Fleet 1.48 has it (`new-symbols-tree-tool`,
  `jump-to-symbols-tree-tool`), so the ids, the name and the behaviour are
  Fleet's, seen in Fleet through `xprobe.py`: every node open, source
  order, the caret's node selected, a click or an arrow moving the caret
  with the focus kept, Enter handing the focus to the editor, the indent
  measured (24 px). From the IDEs, two switches Fleet lacks:
  `weep/symbols-tree/sort-alphabetically` (off) and
  `weep/symbols-tree/follow-caret` (on, Fleet's way; off in both IDEs).
  The symbols are the popup's, so the two cannot disagree.
- **Bookmarks** (`bookmarks.rs`, `bookmarks_tool.rs`,
  `editor/bookmarks.rs`). A store on the breakpoints' pattern, whose
  edit-following code is now generic (`breakpoints::OnLine`): lines
  followed through edits, a deleted line's bookmark kept as invalid and
  restored by undo (both IDEs), renames and deletes through WEEP, kept in
  `layout.json`. `weep/toggle-bookmark` at every caret, next and previous
  in line order with wrap, the gutter's right-click menu, a mark in the
  fold column beside a breakpoint, the tool by file with a description
  renamed in place. IntelliJ's chords in the `intellij` preset
  (`assets/keymap/intellij-weep.json`).
- **TODO** (`weep_search::todo`, `todo_tool.rs`). On Text Search's walk and
  rows; both IDEs' patterns (`\btodo\b.*`, `\bfixme\b.*`,
  case-insensitive; `weep.todo.patterns`), comments only (the syntax tree's
  comments, `SyntaxTree::comments`; every match in a file of no known
  language), a block comment one row, indented lines below part of the
  same TODO. Follows unsaved text; a file rescanned 300 ms after its
  edits. The editor paints TODOs with Fleet's `comment.todo`.
- **Goto's other kinds** (`weep_search::everywhere`, `goto/kinds.rs`).
  Fleet's Goto has none of them (seen). A typed query adds groups after
  "Found": Run Configurations, Branches, Snapshots, Snippets, Commits, five
  rows each; a branch that starts with the query leads, as in both IDEs.
  Enter on a branch shows it in History and never checks out, a commit
  matches by hash prefix only and opens History on it (both as the IDEs),
  a run row runs and Alt+Enter debugs (the Run & Debug popup's keys).
  `weep/goto/git` is the titled list. No `git` process before a query is
  typed.
- **Recent locations** (`recent_locations.rs`, `goto/locations.rs`).
  `weep/recent-locations` in the Goto frame: the file, the enclosing
  symbol, how long ago and five highlighted lines a place, newest first,
  25 at most, a "Changed" chip the same action toggles, Delete removing a
  row, typing filtering on the code; Ctrl+Shift+E in the `intellij`
  preset. Recorded where the navigation history records, when an editor
  is left and on every edit; a place's line follows the edit log; kept in
  `layout.json`.
- **Type hierarchy and the marks for any server** (`weep_lsp::hierarchy`,
  `impls`, `weep_syntax::relations`). The three type hierarchy requests,
  shown in the Hierarchy tool (the Call Hierarchy tool renamed) with a
  switch between subtypes and supertypes; `weep/type-hierarchy`. The
  gutter marks no longer read rust-analyzer's outline: which declarations
  get one comes from the syntax tree (Rust and the web grammars), the
  targets from `textDocument/implementation`, a declaration request or a
  walk up the supertypes, each asked of the first server that provides it;
  overridden and overriding added. Fleet's `go-to-sub` and `go-to-super`
  are bound, and M9's `weep/go-to-implementations` is gone for the first.
  **No server in the table answers a type hierarchy on this machine**
  (rust-analyzer has none; vtsls 0.3.0 says so and refuses, against the
  WebStorm report's note): the protocol is tested against the real gopls
  and the app's side was seen through a stand-in before vtsls. Checked
  again on 2026-12-07 over stdio, each server's `initialize` and a real
  prepare request: vtsls 0.3.0, typescript-language-server 5.3.0 and
  6.1.0 (over TypeScript 5.9.3) and TypeScript 7.0.2's own server
  (`tsgo --lsp`) all refuse it, and the 7.1 release candidate's server
  registers call hierarchy alone. It will not come through `tsserver`
  (microsoft/TypeScript#63052 was refused for the JavaScript
  implementation), so the one to watch is the TypeScript 7 server
  (microsoft/TypeScript#45877): a TypeScript server's `initialize` saying
  `typeHierarchyProvider` is the sign, and WEEP asks by that alone.
  **Since 2026-12-24 seen with servers that answer** (the packs brought
  them; each a live test in `weep-lsp`, prepare, one level up, one level
  down, and `textDocument/implementation` where the marks ask it):

  | Server | Says it | Prepare, supertypes, subtypes | Marks |
  |---|---|---|---|
  | Eclipse JDT LS 1.58.0 | yes | all three | below and above |
  | clangd 21.1.8 | yes | all three | below and above |
  | gopls 0.22.0 | yes | all three (`null` for none; an error off a type's name) | below and above |
  | roslyn-ls 5.7.0 | yes | all three | below and above |
  | csharp-ls 0.24.0 | yes | all three | below for interfaces and their members alone, above |
  | kotlin-lsp 271.4960.0, no build file | yes | prepare and supertypes; subtypes `[]` | implementation `null`; none |
  | basedpyright 1.39.3 | no, refuses | none | below only |
  | vtsls 0.3.0 | no, refuses | none | below only |
  | rust-analyzer | no | none | by its own declaration request |

  Changed for them: C++'s classes and virtual functions are candidates
  (`weep_syntax::cc`), a Java method of a class that itself inherits may
  be overridden too, the tool opens on the supertypes when a type has no
  subtype, a root with nothing below it says so ("No supertypes of
  Shape"), and a row shows its kind's badge. Nothing of the wire code
  needed mending. Seen in the app in both skins with JDT LS, clangd and
  gopls: the marks and their tooltips, a mark opening its one target or
  listing its several, the tree opened, switched and left empty; an
  upward mark and a tree row clicked with JDT LS alone. C#'s came the
  same day (`docs/csharp.md`, "The inheritance marks"), seen with both
  its servers; Kotlin's was not looked at in the app.
- **The author as code vision** (`weep_git::blame::code_author`,
  `code_author.rs`, `workspace/authors.rs`). An entry in the code vision
  row over a declaration the outline knows: the owner of most lines, `+N`,
  `new *` for uncommitted ones, as both IDEs word it; a click is Fleet's
  `git/toggle-blame`. One `git blame` a file, off the main thread, again
  when HEAD or the file changed. `weep.editor.showCodeAuthor`, **off by
  default** where both IDEs have it on: Fleet shows no author, and off
  keeps Fleet's scenes as they were.

**The closing look** (2026-12-07; the merged tree as a release build,
`xprobe.py`, a Rust fixture with a nested package and two authors' commits
and a web fixture with no Rust). Every surface above was opened in one
session in the fleet skin and, less far, in the tui skin (not exercised
there: next and previous bookmark, the type hierarchy and the two go-to
ids, the author entry's click, Goto's commit, run, snapshot and snippet
rows, a target run, Rerun Failed). On the web fixture neither Tests, Cargo
nor Coverage is in Goto's Tools, none of their actions nor the linter's in
Goto's Actions, no toolchain or checker item shows, and Symbols,
Bookmarks, Problems, TODO and recent locations work. Bookmarks,
breakpoints and recent locations come back after a restart. Found and
fixed: WEEP stopped ("cannot read Workspace while it is already being
updated") on Refresh TODO and on any file created, renamed or deleted once
the TODO tool had scanned, the scan reading the workspace from inside its
own update (now deferred, `workspace/todo.rs`); Goto listed a Snippets
group for almost any query, a snippet's short key matching scattered
letters (now only a key the query is, starts or holds as a word).

**The quiet test** (`tools/fleet-probe/quiet.py`, the merged build against
the commit the branch started from, both release; Fleet's shots are M10's):
45 scenes, 325 shots a build, `compare.py`'s verdict the same on every one
(40 pass, 133 differ, 81 with no Fleet shot, 71 with no scan), 282 of them
the same to the pixel. What differs by M12: the new tools' rows in Goto's
Tools and the `+` chooser, the Settings pages with the two new rows, and
the Snippets group since removed. Under an execve trace both builds start
the same programs and no `node`; the merged build alone runs
`git for-each-ref` in 11 scenes, Goto reading the branches once a query is
typed (the same program, a new subcommand; not narrowed to its call).

**Left.**

- **The gaps closed after the closing look** (2026-12-07, each seen on a
  screen in both skins; `docs/fleet-probe.md` and `docs/tui-skin.md` have
  the forms). A panel's tab row too narrow for its tabs scrolls under its
  `+` as Fleet's does (measured in Fleet: nothing shrinks, a cut end
  fades, a clicked or opened tab is brought in whole; `tiling::RowScroll`,
  `workspace/tab_strip.rs`). The focus rests on something on screen after
  a restart, so keys answer with the file tree not shown. The tui `+`
  chooser stays inside the window and scrolls. A warning that went
  missing after a save was WEEP's doing since M11: rust-analyzer publishes
  and also answers a pull, without the check's diagnostics, and the
  answer replaced the published list; the two are now two lists. The
  Symbols tool, its popup and Goto's symbol rows draw Fleet's badge for a
  kind and Fleet's label for an impl. The Tests tool's tui toolbar fits a
  narrow panel. The tui code vision row separates its entries; glyphs the
  tui font lacks are gone from the TODO tool and the snapshot row. WEEP's
  own chords in the `intellij` preset come one way
  (`intellij-weep.json`, `weep_keymap::Keymap::merge_preset`). The
  closing look's "Tests tree drops the passed row after Rerun Failed" was
  no defect: the row was below the fold of a stacked tool.
- **A second round and the final look** (2026-12-07). Closed: only
  glyphs the bundled JetBrains Mono has are drawn, seven it lacks
  replaced (`↵` in every hint row by `⏎`; `skin::glyph_tests` reads the
  fonts and fails on a literal they lack); a recent location's time kept
  whole and its symbol cut; the Search, TODO and Snapshots rows' blank
  cells; the tools ordered by name ignoring case; a narrow Tests header
  giving way before its buttons; the Symbols tool listing what Fleet's
  lists for Rust, TypeScript, JavaScript, TSX, TOML, JSON and Markdown,
  each seen in Fleet first, with Goto's symbol search still finding what
  the tool leaves out and the Symbols in File popup listing the tool's
  rows as Fleet's does; the crumbs Fleet's one name, the innermost symbol
  holding the caret, where WEEP showed the chain to it
  (`docs/fleet-probe.md`, "The Symbols tool against Fleet's, per
  language"). The final tree's release build was then looked at in both
  skins, every fix above and M12's own surfaces again. Found there and
  fixed: WEEP stopped on a file renamed, created or deleted while the
  Search tool held results (the TODO tool's fault of the closing look,
  in the Search tool and Goto's Text Search since before M12; their
  rescans are deferred too). The quiet test again, this build against
  `main`: 45 scenes, 325 shots, `compare.py`'s verdict equal on every
  one, 210 the same to the pixel; of the 115 others 64 are the crumbs now
  one name, the rest the Settings rows, the new tools' rows, badges in
  Goto, the focus now kept after Goto closes, and noise. Both builds
  start the same programs; the new one alone runs `git for-each-ref`, in
  the 11 scenes that type into Goto.
- Still open from the final look: a syntax error is listed twice after a
  save, once as rust-analyzer's own and once as the check's from rustc,
  with the editor's badge counting 2 (two true reports the pull's answer
  used to wipe one of; whether to fold them is not settled, and Fleet was
  not seen on it); once, not again, a closed file's check warning was
  missing from the Problems tool for some seconds. The rest of that list
  is settled (`docs/fleet-probe.md`, "Narrow panels, and the panels'
  tools over a restart"): a keymap preset has been applied while WEEP
  runs since 2026-12-14, and on 2026-12-25 the narrow headers and rows of
  the TODO, Search, Problems, Snapshots and Tests tools, the badge over
  an editor row's last tab, the frame line through the active tab's text,
  the Settings search field's prompt, a renamed file in the recent files,
  also when another program renamed it, and the panels' tools, which come
  back after a restart as Fleet's do. Still different from
  Fleet in the Symbols tool: a TypeScript type alias keeps its name
  (Fleet's row reads `interface`), the popup keeps Goto's indent, a JSX
  badge's `<>` is the font's ligature.
- The second user is still to come: each seam has one real implementation
  and one in tests. `rust_tools.rs`, `cargo_tool.rs`, `CargoState` and the
  crate `weep-cargo` keep their names though what they hold is common; the
  build tool's tab reads "Cargo" for any build tool. For the owner to
  decide, ids that name cargo or a Rust command for something common:
  `weep/cargo/jump-to-tool`, `weep/cargo/refresh`,
  `weep.cargo.registryLookups`, `weep/linter/use-check`,
  `weep/linter/use-clippy`, `layout.json`'s `cargoFeatures`.
  **Decided** 2026-12-09: neutral ids with the old ones as aliases;
  `weep/build/jump-to-tool`, `weep/build/refresh` and `buildChoices`,
  `weep.cargo.registryLookups` kept as crates.io's own
  (`docs/weep-ids.md`).
  The second user came with the web pack (2026-12-08, `docs/web.md`):
  four test runners, npm's build tool with its coverage and manifest help,
  the Node.js toolchain kind. The tab and Goto's titles now name the build
  tools present; the names and ids above stay for the owner.
- Tests: Show Passed and Show Ignored, export, gutter icons taking a
  test's status; a test that is also a container (Go's subtests). Of
  several projects of one build tool only the first keeps its choices.
  Coverage runs one project. Problems: quick fixes on a row, a count on
  the tab. Symbols: no button for the two switches, which last a session.
  Bookmarks: mnemonics and lists were left here and built 2026-12-24
  (below, "Bookmarks: mnemonics and lists").
  TODO: the IDEs' other tabs and filters. Goto: no "more" row past five.
  Recent locations: a deleted row stays in back and forward. A member
  that both implements and is overridden shows one mark.
- Not determined by the live pass: the bookmark chords (F11 reached the
  IDEs as Alt+F11 under Xvfb), how far apart two recent places must be
  (WEEP merges within 3 lines, an estimate), whether Project Errors keeps
  a closed file, the Coverage view (not observed in either IDE).
- **Windows** (2026-12-07): the release build packaged
  (`tools/windows/package.ps1`, its checks passing) and CI's Windows
  recipe run, which leaves the adapter tests out (no `lldb-dap` there):
  1,563 passed and 6 failed, all six fixed in `d4bac8c`. After the fixes
  the three crates they touch passed, and the whole recipe was run again
  at `bdfe718`, the Mac's two fixes in it, from a clone on the machine's
  own disk: 1,570 passed, none failed. One fault was
  WEEP's own and not only a test's: a drive letter went to a server in
  upper case where rust-analyzer answers in lower, so its locations did
  not equal WEEP's (three live tests; now written in lower case). The
  rest were the tests': paths compared as text, cargo's names with the
  `\\?\` prefix, a `CARGO_TARGET_DIR` in the environment. Seen on a
  screen in the fleet skin, through `winprobe.py` on a generated Rust
  fixture (38 shots in three scenes): the new tools in Goto's Tools;
  Symbols following the caret; bookmarks toggled, in the gutter and in
  the tool, next bookmark; TODO with a TODO and a FIXME; the Problems
  tool with the check's warning; Goto's branch row and `weep/goto/git`;
  the Cargo tool's targets; the code vision row, the gutter marks and the
  two status items; a module's tests run from its symbol with the tree
  and the panic text; Rerun Failed keeping the passed row; the call
  hierarchy with a caller in `benches/`; recent locations after an edit
  with the Changed chip; and a bookmark and the recent locations back
  after a restart. Not covered there: the tui skin, a web-only workspace,
  the author entry, the type hierarchy, a coverage run, the debugger.
- **macOS** (2026-12-07): built, the whole test suite passing (1,613
  tests in 49 targets, the app's among them) after two faults the tests
  found, both fixed, and the release build looked at. DuckDB's
  statement parser was a connection a thread, closed by the thread's
  destructors after DuckDB's own thread-local state was gone (a crash in
  `duckdb_edits` on every run; now one connection for the process, never
  closed, `3d1fe5b`). The M9 debug fixture's main stopped before both
  workers had settled, so the parallel stacks test now and then found
  three stacks (main waits 150 ms first, `e48fffb`; the race is made
  narrow, not removed). Seen on a screen in the fleet skin, through the
  Mac's probe driver on a generated Rust fixture (39 shots in two
  scenes): the checker's and the toolchain's status items; a bookmark
  toggled, its gutter mark and its row in the tool; the Symbols tree; the
  Cargo tool's package with its targets; Goto's Branches group and
  `weep/goto/git`'s branch and commit; the Problems tool empty on a clean
  fixture; TODO with a TODO and a FIXME in two files; a test run from its
  function with the tree, the time and cargo's line; the call hierarchy
  with its callers; recent locations after three jumps with symbol, time
  and preview; a snapshot made and listed; a bundled snippet leading the
  completion; the author entry in the code vision row with
  `weep.editor.showCodeAuthor` on. Coverage did not run: the `llvm-cov`
  on PATH was LLVM 21 against rustc's LLVM 23, and the tool said so and
  named `LLVM_COV`, so the stripes and the per-file rows are unseen
  there. `weep/type-hierarchy` on a struct left the call tree in the
  Hierarchy tool and raised a notification, which was not opened. Toggle
  Bookmark also brought the Bookmarks tool to the front; whether it
  should is not settled. Not covered there: the tui skin, a web-only
  workspace, Rerun Failed, manifest help (the fixture has no
  dependencies), run configurations in Goto, a restart, the debugger.
  Both machines' shots are kept beside the checkout, in
  `../weep-probe/m12/` (`macos`, `windows`).
- Found on Windows, none of them Windows': a jump through Goto (Symbols in
  File, a symbol row, Text Search) within one file adds no recent location
  and no `back` entry, `open_goto_target` never recording the place it
  leaves (Fleet not yet seen on it); the open files are not kept across a
  restart (`layout.json` has no field for them); in a narrow editor
  region the empty pane's tiles and recent files are cut at the left edge
  (not looked into; thought older than M12).
- **Bookmarks: mnemonics and lists** (2026-12-24, Linux; `bookmarks.rs`,
  `bookmarks_tool.rs`, `editor/bookmarks.rs`, `workspace/bookmarks.rs`,
  `list_popup.rs`' chooser form). Fleet's inventory was read again and has
  neither, so the ids are WEEP's (`docs/weep-ids.md`); the behaviour is
  the same live pass's.
  - **Mnemonics.** A bookmark may carry a digit or a letter. It is unique
    in its workspace: given to another line it moves there and the
    bookmark it was on goes; given again on its own line the bookmark
    goes. The IDEs ask before a taken one moves ("Ask Before Rewriting
    Mnemonic", on by default); WEEP moves it without asking, the chooser
    saying where each taken one is. `weep/bookmarks/toggle-<digit>` and
    `weep/bookmarks/goto-<digit>`, twenty actions so the keymap can bind
    each: the IDEs' Ctrl+Shift+digit and Ctrl+digit by default where
    Fleet's keymap has nothing on the chord (not Ctrl+Shift+7 and 0, not
    Ctrl+0 and 9; on macOS not Ctrl+Shift+1 and 2), the rest unbound in
    the Keymap tab. `weep/bookmarks/toggle-with-mnemonic` (Ctrl+F11 in the
    `intellij` preset, and the gutter's menu) opens a chooser in the Goto
    frame, a row per mnemonic with where it is taken; a typed character
    gives it at once. The letters are reached through the chooser alone.
    The mark in the gutter and on the tool's row is WEEP's chip, the
    character on the bookmark's yellow.
  - **Lists.** A workspace starts with one list named after its folder,
    and nothing of lists shows until a second is made
    (`weep/bookmarks/new-list`, or New List in the tool's menus: a field
    in a row of its own). Then each list is a foldable row with its count
    over its files, "default" after the one new bookmarks go to; a list is
    renamed in place (F2), made the default, deleted (Delete; Fleet's
    confirm dialog when it holds bookmarks, which go with it; the only
    list stays), a bookmark moved through its menu's Move to List. A
    description was already edited in place.
  - **Kept** in `layout.json`'s `bookmarks`: the M12 array with a row's
    `mnemonic`, and only with a second list (or the first renamed) an
    object of `lists` and `marks`. The array is still read (a test holds
    an old file's text) and still written while there is one list.
  - **Tested** as plain functions: a mnemonic's uniqueness, move and
    toggle, one that undo brings back while another took it, the scope of
    a workspace, the lists' rules, both file forms, the chooser's rows,
    the tool's rows with and without lists; the bundled keymap's new
    chords per platform under the `intellij` preset.
  - **Seen** through `xprobe.py` on the Rust fixture in both skins
    (`scenes/bookmarks.json`, displays 360 and 361, 17 shots each): no
    bookmark and nothing new; Ctrl+Shift+1 opening the tool with the chip
    in the gutter and on the row; the chooser with 1 and 3 taken and B
    typed; 1 moved to another line by its chord; Ctrl+3; the new list's
    field, the lists as groups, a bookmark moved to the second list, that
    list made the default, renamed in place, and deleted after the
    dialog, the tool then as with one list and `layout.json` an array
    again. The quiet test's sense: five scenes (`editor`, `gutter`,
    `panels`, `fold`, `tabs`) played by `quiet.py` on this build and on
    the main checkout's started the same programs, and 18 of 24 shots are
    equal to the pixel; the six others differ by a caret's blink, the
    check's status text and code vision arriving, none by a bookmark.
  - **After a review** (2026-12-24). A focused terminal's program gets
    Ctrl+2 to Ctrl+8 again, which the bundled keymap's jumps had taken; a
    user's own binding of one still runs there (`terminal::bind_keys`).
    Undo gives a deleted line's bookmark back as its invalid one was left:
    in the list it was moved to, under its new description, without a
    mnemonic another line took meanwhile in whichever file, and not at all
    when it was deleted in the tool. A jump to a bookmark whose file does
    not open moves nothing, and one whose tab is docked in a panel moves
    that tab's editor. A workspace is forgotten with its last window: its
    bookmarks and lists leave the store, being in `layout.json`.
    One open workspace inside another: a bookmark under both lies in a
    list of each, so each one's save keeps its own; and **a mnemonic
    belongs to the innermost open workspace over its file**. Both may have
    a 1; a window goes to its own first, else to the nested one's, and an
    entry says a mnemonic once, its own before a nested one's, which is in
    that one's own entry. Closing the inner one leaves its 1 to the outer
    if that has one, and opening it again gives it back. What two entries
    written at different times say of one file is matched mark by mark
    (line, mnemonic, description, then order), a guess where lines without
    either moved while only one was open.
    Tested as plain functions of the store and with gpui's own keymap;
    seen through `xprobe.py` (display 840, the fleet skin): a program in
    the terminal printing 00, 1b, 1c, 1d, 1e, 1f and 7f for Ctrl+2 to 8,
    the undo, the docked tab, the missing file, and two nested windows
    with a 2 each, the inner one closed and opened again.
  - **Left.** Goto has no bookmarks group (M12 built none, so none was
    added). No overview mark on the scroll bar (the IDEs have one). Lists
    cannot be reordered, and a bookmark is moved by its menu, not dragged.
    The chooser takes no description as the IDEs' popup does (F2 in the
    tool gives one). A file outside every workspace has its own scope for
    mnemonics and no lists. macOS and Windows unseen; the macOS chords
    Ctrl+digit meet Mission Control's where the user has those on.

#### M13 The terminal knows what runs in it (M; built 2026-12-23 on macOS, seen and measured on Linux 2026-12-24, Windows unseen)

Not from Fleet and not from an IDE: the behaviour is Rex's (Superlogical's
terminal multiplexer, 1.0.1; its public documentation read and its server
probed on macOS, 2026-12-23). A deliberate departure at the owner's ask.
Two parts: a terminal's tab says what its program is doing, and closing a
terminal does not lose that program by accident. The second uses what the
first knows, so they are built in this order.

**Where WEEP stood** (read in the source 2026-12-23). `vte` drops every
OSC this needs (9, 9;4, 133, 777, 7501) as unhandled. A terminal's tab
always says "Terminal", with no state; a run tab has its green dot and
failed badge. Closing a terminal ends its shell without a word, quitting
asks about unsaved work but not about running programs, and
`tabs/reopen-closed-tab` opens files only.

**Part 1: program status (S to M)**

- **The protocol** is OSC 7501, the Program Status Protocol, an open draft
  (revision 0.4, 2026-10-10,
  `https://www.superlogical.com/rex/docs/build/program-status.md`). A
  program reports `idle`, `working`, `blocked`, `done` or `error`, with an
  optional `kind` (`permission`, `question`, `auth`), `progress`, `app`,
  `title` and `msg`; records are kept by `id`, `a/b` under `a`. Claude Code
  2.1.357 speaks it: asked in a bare PTY, it queried `7501;?` and then sent
  `state=blocked:app=claude-code:kind=permission`. OSC 9;4 (progress) sets
  the root record until a 7501 report comes, then is ignored until a full
  reset. OSC 9 and 777 are notifications, not state: out of this milestone.
- **The library** is a gpui-free `status` module in `weep-terminal`: the
  parser with the draft's hard limits (4096 bytes a sequence, 256 records,
  the base64 and control character rules, a bad report dropped whole) and
  the store of records, tested with tables of bytes and results.
- **The seam.** `alacritty_terminal`'s `EventLoop` takes any `EventedPty`,
  so a wrapper whose reader copies the bytes to a scanner sees them before
  `vte` does; it must keep its state across reads, a sequence being cut
  anywhere. What it finds goes into the same event channel as Alacritty's
  own events: the answer to `7501;?` must be written before the answer to a
  `CSI c` sent after it, or the program takes the protocol as unsupported.
- **How long a record lives.** `working` and `blocked` go when the program
  that reported them ends; `done` and `error` stay until the user has come
  back to the terminal and pressed a key; a full reset clears all. Seen in
  Rex's server: `working` and `blocked` were gone once the script had ended,
  `done` stayed after its command. The draft ends them at the shell's prompt
  (OSC 133), which WEEP does not hear, so WEEP remembers the PTY's
  foreground process group at the report and drops them when it is gone
  (Linux and macOS). A report of the shell's own (a script's `printf` at the
  prompt) goes after two seconds back at the prompt, or at once at an
  OSC 133 `A` from a shell that marks its prompt. Windows has no foreground
  group: a record there stays until the program changes it (to be tried).
- **On the tab.** Working: the run tab's still dot, not a spinner, which
  would draw frames all the time; a bar when there is a progress.
  Blocked: a dot that asks for attention. Error and done: the run tab's
  badge and a blue dot, until seen. Of several records the most pressing shows: blocked,
  error, working, done, idle. The message is in the tooltip, as plain text
  with invisible and direction characters taken out, never as markup. Both
  skins; the pieces are the run tab's, and each new constant is an estimate
  in `docs/fleet-probe.md`.
- **A system notification** for blocked, error and done, only while no WEEP
  window is active, rate-limited (five seconds between two of a terminal,
  unless the later presses more), naming the workspace and terminal it came
  from. On Windows and macOS a terminal's newer one takes the place of its
  older; on Linux they stack until dismissed, since gpui 0.3 hands the tag to
  no XDG server (each with a waiting thread of gpui's until it is closed). A
  program's words are escaped for an XDG server, which may read markup. gpui 0.3 has
  `App::show_system_notification`; macOS delivers it only from an app
  bundle. A click brings the terminal forward.

**Part 2: closing without loss (S to M)**

- **What counts as busy**, one tested plain function used by every way of
  closing: the program's own record when it has one (working, blocked, or a
  done or error not yet seen: busy; idle: not, while the program that said
  so is the one in the foreground), else whether anything but the shell is
  in the foreground. A program that reports nothing
  (`npm run dev`) is so still asked about, which Rex's rule, by status
  alone, does not say it does. On Windows a shell is busy while it has a
  child process, whatever `idle` was said: nothing there tells whose word
  it is, so an agent waiting at its prompt is asked about too.
- **The question** is Fleet's confirm dialog, naming the program, when a
  busy terminal is closed. Closing a window and quitting ask once for all
  their terminals, in the unsaved changes dialog when both are due, never
  two dialogs in a row. macOS' Dock Quit still cannot be refused
  (`workspace/closing.rs`).
- **Undo.** `tabs/reopen-closed-tab`, Fleet's id, gets a closed terminal
  back too, in the order things were closed. For a while after the close the
  shell is only hidden and its program runs on, so it comes back as it was,
  in its old place; after that it is ended, and reopening gives a new shell
  in the same folder. A hidden terminal still counts as busy when its window
  closes or WEEP quits, and is ended with it.

**Ids** (proposed; Fleet's inventory has none for these, and
`docs/weep-ids.md` gets the rows when they are built):

| Key | Values | Default |
|---|---|---|
| `weep.terminal.programStatus` | bool | `true` |
| `weep.terminal.statusNotifications` | bool | `false` |
| `weep.terminal.confirmClose` | `never`, `automatic`, `always` | `automatic` |
| `weep.terminal.undoCloseSeconds` | 0 (off) to 600 | 60 |

**Steps.** (1) The parser and the store. (2) The wrapped PTY, the answer to
the query, records' ends. (3) The tab's marks and tooltip in both skins.
(4) System notifications. (5) Busy, the question, closing a window and
quitting. (6) Undo.

**Done when**

- a sequence cut at every byte gives the same records, and random bytes
  through the scanner change nothing in the grid;
- the real Claude Code shows blocked at a permission question and done
  after a turn, its mark gone once seen;
- a busy terminal cannot be lost by one click, and an undo within the time
  finds the same process id;
- the quiet test: with no program reporting, every Fleet scene is as it
  was, no process more is started, and heavy output is measured with and
  without the scanner;
- Linux, macOS and Windows have been looked at. ConPTY may swallow an OSC it
  does not know: to be seen first, since on Windows part 1 hangs on it.

**Seen on macOS (2026-12-23)**: every mark in the Fleet skin, waiting and
failed in the tui skin; Claude Code 2.1.357 at its trust question; the
question for a program that reports nothing; one question for unsaved files
and programs together; a closed terminal back with the same process id, and
after the wait a new shell in the same folder. The scanner alone reads 1.2 to
4.3 GB/s, two to three times what `vte`'s parser does. **Not seen yet** on
macOS: a system notification (it needs the app bundle), a terminal among
the editor's tabs.

**Seen on Linux (2026-12-24)**, lane `m13-linux`, the release build
headless through `xprobe.py` (displays 200 to 202, scale 2, bash 5.3 as the
terminal's shell), the reports sent by three small scripts (`printf` of an
OSC 7501 or 9;4, then `sleep`), in both skins:

- **The marks**, in the Terminal tool's tab and, the tab dragged there,
  among the editor's tabs: working (the green dot; `▶`), working with a
  progress (the bar; the tui skin `▶`, the percent in its tooltip), blocked
  (the yellow dot; `?`), error (the red badge; `!`), done (the blue dot;
  `✓`). The tooltip reads "build: working (compiling crate 3 of 7)",
  "build: waiting for your permission (may I…", "build: stopped by an
  error (it broke)"; in the Fleet skin a long message is cut by the
  tooltip's own width, the folder after it first.
- **A record's end.** The foreground group rule holds on Linux
  (`/proc/<pid>/stat`'s `tpgid`, tested on a made-up line too): `working`
  and `blocked` went within a second of the script's end, by Ctrl+C and by
  itself with no key typed; `done` and `error` stayed past their script's
  end and went at the first key. A `printf` typed at the prompt showed its
  dot and lost it between one and four seconds later. `7501;?` followed by
  `CSI c` was answered in that order (`]7501;?:states=…` before `[?6c`).
- **OSC 9;4**: the bar for `1;65`, the dot for `3`, the badge for `2`,
  nothing after `0`, each gone with its script. In a terminal that has
  heard a 7501 report it shows nothing until `reset`, as the draft has it.
- **Closing.** A reporting program: "Close the terminal?", "build is
  running in it. Reopen Closed Tab gets it back within 60 seconds."; Cancel
  left the keyboard in the terminal. `sleep 300`, which reports nothing:
  the same question naming `sleep`. With something unsaved (`autoSave`
  off), Alt+F4 and Ctrl+Q each asked once: "Save changes before closing?
  Some files have unsaved changes. sleep is running in a terminal and will
  be ended."; with nothing unsaved "Close the window?" and "Quit WEEP?".
- **Undo.** Closed with `sleep 300` running, the shell and its `sleep` ran
  on unseen (`ps`); Ctrl+Shift+T brought the tab back in its place, among
  the editor's tabs too, and `echo $$` gave the same process id. With
  `weep.terminal.undoCloseSeconds` 5, the shell was gone seven seconds
  after the close, and reopening gave a new shell (another id) in `src`,
  the folder the old one had been in.
- **A system notification**, with `weep.terminal.statusNotifications` on:
  gpui sends it over D-Bus (`org.freedesktop.Notifications`), so it was
  seen without the desktop, on a session bus made for the run
  (`XPROBE_BUS`) with dunst 1.13.2 on the run's own display and another
  program's window active: "ws: Terminal", "build: waiting for your
  permission (may I write to Cargo.toml)". A click on it brought WEEP's
  window forward with that terminal focused. With WEEP's window active a
  `done` sent none. Not tried: a desktop's own notification service, the
  five seconds between two.
- **The quiet test** (`tools/fleet-probe/quiet.py`, this tree's release
  build against `main`'s, `46af4e4`, built from `git archive`; all 59
  scenes with WEEP steps, 8 at once, every WEEP under `strace -f -e
  trace=execve`): every play ended well, and both builds started the same
  programs (`.cargo-wrapped`, `bash`, `cargo`, `clear`, `dircolors`, `git`,
  `harper-ls`, `less`, `ps`, `rust-analyzer` and its proc-macro server,
  `rustc`, `seq`, `sh`); only one build: none. Of 425 shots a build 376 are
  equal to the pixel. The 49 others: 22 the fixture's own folder in a
  terminal's prompt or a tooltip (the harness gives each build its
  folder); 8 the Settings list's scroll bar, the list longer by this
  milestone's four rows; 5 the caret's blink; 1 the process ids in the
  attach list; 13 (`popups`, `splits`, `goto`, `leftovers`,
  `settings-live`, `debug`) by what had arrived when the shot was taken (a
  completion list, rust-analyzer's hints, a key hint fading), each equal
  when those six scenes were played again, where 3 of 51 differed: the
  process ids, a caret, the Settings scroll bar. No Fleet shots were
  compared. The build with the scanner's fix below, on the four terminal
  scenes, `tabs` and `run`: the same programs again, and of 60 shots the
  22 with the fixture's folder differ.
- **Heavy output** (`cargo run --release -p weep-terminal --example
  heavy_output`, 200 MB each of plain lines, coloured words, and OSC 8
  links with titles; the best of three, three rounds, on a machine other
  builds kept busy). The scanner alone: 1.7 to 2.4, 1.4 to 1.6 and 0.83 to
  0.87 GB/s; Alacritty's parser alone, into a grid: 69 to 90 MB/s. `cat` of
  the file in a terminal until its shell had ended, with the scanner 3.50,
  3.86 and 4.42 s at best, without it (`46af4e4`) 3.43, 3.60 and 4.13 s:
  2 to 7 % more, less than the same build differs from one round to the
  next (3.5 to 4.0 s). The links' figure was 0.34 to 0.47 GB/s before the
  scanner passed over a string it does not read to that string's end
  (`status.rs`, fixed here).

Found on Linux and left as it is, for the owner: a shell started inside
the terminal's shell (`bash`, and so `nix-shell`) is a program in the
foreground like any other. Closing asks ("bash is running in it"), and a
report that shell itself sends (a `printf` at its prompt) stays until the
shell ends, another report takes it back or the terminal is reset: the two
seconds' rule knows only the terminal's own shell, and a shell's name does
not tell a prompt from a script that waits for an answer.

**Fixed 2026-12-27** (a review's): an `idle` stayed after its program had
ended without taking it back, and the next program in that terminal was
then closed without a question. It goes with its program as `working` does,
and counts only for the process group that said it, as long as that is in
the foreground. Seen in the build before and after: `idle`, then `sleep`,
closed without a word before and asks "sleep is running in it" after; a
program that said `idle` and still runs closes without a question. On a
session bus made for the run, a message with `<b>` and `<a href>` came raw
before and escaped after, and two notifications of one terminal both came
as new ones. Not tried: Windows, where an agent at its prompt is now asked
about.

**Not seen yet**: Claude Code's `done` after a turn (the real program was
not run on Linux, so `blocked` at its question is macOS' sighting alone),
Windows (`docs/platform-checks.md`, "M13"), and on macOS the two things
above.

**For the owner**

- Decided 2026-12-23: system notifications start off, and a closed terminal
  is kept for 60 seconds.

**Out**, and not promised for later: a server that keeps shells alive past
WEEP, remote hosts, OSC 7577 (a program saying how to start it again),
shell integration (`terminal.shellIntegration`, Fleet's key, still without
an effect), terminals restored at the next start, status on the build and
test tabs. This is no exception to "never: AI": the protocol names no
agent, and any build tool or script can send it.

#### The packs (each M to XL)

Each climbs the ladder for its language and ends with its own document, as
`docs/rust-tools.md` is M9's. The order is the owner's (set 2026-12-02):
Rust, databases and the web first, then C#, Python, Go and Java.

1. **Rust** (RustRover). Done to rung 6 in M9. What stays is the "Left"
   lists in `docs/rust-tools.md` and, from the probe's tiers, what was not
   taken yet: the paste handlers, surround-with and complete statement,
   structural search and replace, a profiler's views. Rust stays the pack
   every common tool is tried on first.
2. **Databases** (DataGrip; XL). Probed 2026-12-02
   (`../jetbrains-probe/datagrip/reports/00-synthesis.md`). Steps 1 to 8
   built 2026-12-03 to 2026-12-06 in `crates/weep-db` and the app, and the
   pack closed on 2026-12-06; the record is `docs/databases.md`. No server
   gives any of this, so it is native work that stands alone, and what
   needs JDBC is out. Three databases done well: SQLite, PostgreSQL and
   DuckDB (the owner's choice over MySQL, 2026-12-02; DuckDB is embedded,
   reads CSV and Parquet, and attaches the other two); MySQL and MariaDB
   came fourth in the revisit. Every id is WEEP's own. The eight steps: the connection file
   with no password in it, drivers and connecting, introspection with a
   cache, the explorer, the console on a plain `.sql` file, the grid (also
   a CSV file's viewer), the grid's editing where the row's key is known,
   completion and the first inspections.
   - Closed as "When a phase 2 milestone ends" asks, on Linux
     (2026-12-06): PostgreSQL, DuckDB, the password prompt and the keyring
     seen in the running app, every surface seen in the tui skin on
     SQLite and its forms written in `docs/tui-skin.md`, and the quiet
     test run (one leak found and fixed: the grid's and the CSV table's
     actions listed in Goto in every workspace). The passes fixed what
     they found, among it a stored password sent to another server under
     the same connection key, two sessions on one DuckDB file being two
     databases, and a lost PostgreSQL connection never noticed;
     `docs/databases.md`, "The closing pass", has all of it.
   - What stays is that document's "Left" lists and its "What was seen"
     table (macOS and Windows unseen, their keyrings too: what to look at
     is in `docs/platform-checks.md`), four points left
     for the owner in its quiet test (a database git ignores below the
     root, the status item for a `.sql` file from outside, the two-second
     look for the connection files, actions answering from a keymap), and,
     from the probe's tiers, what was not taken yet: native export and
     restore, joins across connections through DuckDB, schema compare,
     diagrams. (Parameters and the query plan: step 18, 2026-12-27.)
   - Revisited 2026-12-20 with JetBrains' DataGrip extension for VS Code
     as the reference (the owner's): steps 9 to 15 in `docs/databases.md`,
     "The revisit": Open DDL and Reveal, the run outside a statement and
     column-name hints, query history, the connection form, Parquet and
     spreadsheets as tables with import and more export formats, an MCP
     server for agents with four permissions (`crates/weep-mcp`), and MySQL
     and MariaDB. SQL Server was dropped by the owner on 2026-12-22.
   - Steps 16 and 17 (2026-12-22, two lanes joined the same day,
     `docs/databases.md`). Step 16: TLS for PostgreSQL, MySQL and MariaDB
     in each client's modes (rustls, the system's roots or a CA, client
     certificates; a connection without `ssl` now means `prefer`), and SSH
     tunnels through the system's `ssh` with WEEP as its askpass, known
     hosts checked and an unknown host asked about; the form's fields and
     DataGrip's `ssl-config` and `ssh-properties`. Step 17: a join's
     cardinality as an inlay hint, the MCP tools `query_history` and
     `import_file`, a database file git ignores below the root counted,
     an unsaved CSV's import waiting, the grid's copy as Markdown and as
     INSERTs. Joined: `ssl` and `ssh` in the MCP connection tools (no
     secret through a tool; an agent cannot loosen a connection's
     encryption or trust a host key), Test Connection asking what Connect
     asks, an open SQL file keeping its only connection when another
     appears. Tested against PostgreSQL 17, MariaDB 11.4, MySQL 8.4 and
     DuckDB 2.0.1, over TLS and SSH; seen in both skins; the quiet test
     equal to `bfc6518` but for timing, paths and the Settings page's new
     rows. The MCP server was driven by a scripted client in the app's
     terminal, not yet by a real agent. macOS and Windows not run.
   - Out, as that document says: exact errors in every dialect, the 13
     inspections that need a type system, database debuggers, any
     database reached only through JDBC. All eight IDEs bundle these
     tools, so every later pack gains from them.
3. **Web** (WebStorm, and what seven of eight IDEs bundle; XL). Probed
   2026-12-02 (`../jetbrains-probe/webstorm/reports/00-synthesis.md`; two
   static lanes and a live one). After M11, whose proof is its first step.
   WebStorm runs two engines on every file: its own, for navigation,
   refactorings, the formatter and most inspections, and a TypeScript
   service for errors, types, completion and hints. WEEP has the second
   kind only, and here it is strong: of 74 language features 38 ride on
   what the open servers send, 21 are native work, 15 need WebStorm's
   engine. Around the code (running, tests, debugging, linters) nothing
   needs it. Fleet already has the `run.json` types (`npm`, `node`, `jest`,
   `vitest`, `mocha`, `nodeAttach`, `browser`) and the keys (`nodejs.*`,
   `prettier.*`). In order:
   1. JavaScript, TypeScript and TSX at rungs 0 and 1. The server is a
      rule, not a name: TypeScript 7 ships no `tsserver` and offers no
      refactorings or type hierarchy yet, and every framework plugin needs
      a TypeScript 6, so `vtsls` over a TypeScript 6 is the default, the
      project's own compiler is used where it has one, and the TypeScript 7
      server is a choice (all checked against the packages);
   2. ESLint as a second server on the file, Prettier on its CLI, and the
      on-save pipeline (Stylelint, ESLint, Prettier, in that order, all
      off by default as in WebStorm);
   3. HTML, CSS and JSON through their servers, with CSS and script inside
      HTML;
   4. `package.json`: scripts as run icons, the Node runtime as the
      toolchain, version help on the pattern of `weep-crates`;
   5. tests: WEEP's own small reporter for each runner (Vitest, Jest,
      Mocha, node:test), shipped with WEEP and passed to the user's test
      run as WebStorm passes its own, since the runners' own outputs are
      uneven, with those outputs as the fallback; the gutter icons from the
      syntax tree;
   6. debugging Node and Chrome through vscode-js-debug over DAP, which
      needs a session per child process in `weep-dap`;
   7. the frameworks, a server each, in the owner's order: Vue, Tailwind,
      Svelte, Astro. React needs nothing beyond TypeScript. Angular is not
      planned (its server needs a TypeScript 6 beside it).

   Out: the refactoring dialogs (Change Signature, Pull Up, Extract
   Superclass, Safe Delete), about 110 of WebStorm's intentions, its
   formatter's 250 options (Prettier stands in; without it the TypeScript
   server's formatter), Live Edit. None of these servers is on a machine
   by default, which is what rule 4's asked-for install is for.
   - **Built.** Step 1 with M11 (2026-12-03 and 05); steps 2 to 6 on
     2026-12-08 and 09, in five lanes at once (format, markup, package,
     tests, debug), merged and wired on the branch `web` the same days,
     then reviewed by three independent passes and fixed (2026-12-08 and
     09). The record is `docs/web.md`, with each lane's own in
     `docs/web/`. Two new crates, `weep-format` (Prettier and Stylelint on
     unsaved text, their answers as minimal edits) and `weep-npm`
     (`package.json` behind the common build tool's tool, coverage and
     manifest help); Node.js is a second `weep-toolchain` kind, Fleet's
     seven run.json types run and debug, four reporters of WEEP's own feed
     the Tests tool, js-debug runs as a server with a session per child
     process, HTML, CSS, SCSS and Less have their grammars, with embedded
     languages as layers, and they and JSON their servers. Every web process
     starts under the workspace's Node.js. Nothing goes to the network
     unless a key in the user's own settings turns it on or the user
     clicks an install.
   - The review found 26 points (`docs/web.md`, "The review"): among them
     a clean-room breach (labels and defaults read from Fleet's class
     files, withdrawn and taken again from Fleet's own page), a CRLF file
     written with doubled returns, a save lost or written under a dialog,
     a formatter's grandchild holding a save, private package names sent
     to the public registry, schema downloads a cloned repository could
     turn on, a Vitest group's icon running a sibling's tests, test runs
     installing from the network, and the debugger blocking the window
     while js-debug started. All fixed; the two on Windows (the debug
     server's TCP port, its children unreaped) on 2026-12-13 as a named
     pipe and a Job Object, compiled from Linux and not run on Windows.
     What remains to be looked at on Windows and macOS, per pack:
     `docs/platform-checks.md`.
   - Closed on Linux on 2026-12-09 (`docs/web.md`, "The closing pass"):
     the quiet test as scenes against the commit before the pack, the same
     verdict on all 335 shots and no process of the pack started; one leak
     found and fixed (the JSON server for `.fleet/run.json`), and three
     faults (rename without `prepareRename`, a hover's image, Coverage's
     empty words); the pack's surfaces seen in both skins, less far in the
     tui one.
   - **Step 7 built** on 2026-12-09 on `keyboard` (`docs/web/frameworks.md`,
     with a record per lane): a base lane (the language and server rows,
     markers for Tailwind's start, a TypeScript server's plugins, Vue's
     relay to vtsls, the tsdk, the three grammars generated again from
     their pinned upstreams and found the same, several servers answering
     one request), then Vue, Tailwind, Svelte and Astro in lanes of their
     own, then two reviews (the start rules and the quiet rule; requests
     and settings) and their fixes.
   - **Step 7 closed** on Linux on 2026-12-09 (`docs/web/frameworks.md`,
     "The closing pass"), with everything else merged on `keyboard` since
     `f8177b5`: the quiet test against `f8177b5` with every framework
     server on `PATH`, the same verdict on all 335 shots, the same
     programs and none of the frameworks' (no `node`, `sh` or `watchman`);
     every pixel difference accounted for (the toolbar's sizes, `target/`
     and `Cargo.lock` shown by the folder look, the Settings group
     search); the six framework scenes seen in both skins, the Settings
     page's Tab stops, group search, resets in both scopes and scrolling,
     a panel toggle, the panels' hold and files made outside WEEP checked
     on screen. Nothing found to fix.
   - What stays: `docs/web.md`'s "Left" and each lane's; the TypeScript 7
     server as a choice (step 1); step 7's "Left" (Svelte's colours and
     Tailwind's surfaces not measured against Fleet, rename, links and
     inlay hints from the first server only, the project checkers of
     decision 10); macOS and Windows.
4. **C# and F#** (Rider; XL). Where the open servers are furthest behind
   JetBrains' engine, with Java: it starts with a written list of what will
   be missing. Fleet's 26 `dotnet/*` actions and 8 keys are the forms.
   - **Probed** 2026-12-20 (`../jetbrains-probe/rider/reports/00-synthesis.md`; a static
     lane and a live one): Rider runs no server and no adapter for C# or F#, ReSharper's
     engine does it all; of 187 feature rows 83 are Tier 1, 44 Tier 2, 60 Tier 3. F# is near
     parity on FsAutoComplete and Fantomas; C# has roslyn-ls's compiler and analyzers against
     ReSharper's inspections and actions.
   - **The list of what will be missing** is written (`docs/csharp.md`, 2026-12-20): 78
     lines, 25 for ReSharper's engine, 23 for JetBrains' own tools, 18 out by scope, 12
     waiting on a decision or a check; the rungs planned, what makes the tools show and the
     network (restore only on the user's click).
   - **The eleven decisions taken** by the owner on 2026-12-20, each as recommended:
     roslyn-ls with csharp-ls as the fallback; FsAutoComplete for F#; netcoredbg, Apple
     silicon without a .NET debugger for now; `dotnet test` with the console lines and TRX;
     roslyn-ls's formatting, CSharpier where the project has it (its `Auto` as Prettier's),
     Fantomas; the solution and project files as the fifth build tool, Fleet's
     `dotnet/solution/*` as aliases of `weep/build/*`, a project file alone bringing only
     that tool; the .NET SDK as the fourth toolchain kind; NuGet help behind
     `weep.nuget.registryLookups` with npm's rules; `dotnet tool` as the third install
     manager; Razor and Blazor at rung 0; one pack, `dotnet`, "C# and F#".
   - **Rung 0 built** 2026-12-20 on `lane/dotnet0` (`docs/csharp.md`, "Rung 0: text"): the
     bundled pack `dotnet` with C#, F# and Razor rows, their grammars (vendored, written
     compact) on Fleet's keys as measured against Fleet, symbols, folds, C#'s
     `complete-statement`, WEEP's own icons; a project file alone brings nothing.
   - **Rungs 1 to 3 built** 2026-12-20 (`docs/csharp.md`, the rung table): the servers,
     run, and `dotnet test` in the Tests tool.
   - **Rung 4 built** 2026-12-22 on `lane/dotnet4` ("Rung 4: debug"): netcoredbg on its
     pipes, found on `PATH` or as a pinned release fetched on a click (none for Apple
     silicon or Windows on Arm); a project, a launch profile and an entry point debugged
     after a build through MSBuild; a test through `VSTEST_HOST_DEBUG`; attach by pid; hit
     counts and log points kept by the client for any adapter that has neither
     (`weep-dap`'s `emulate.rs`). Tested against netcoredbg 3.1.3, seen in both skins.
     The Breakpoints tool's exception filters and its Condition, Log message and Hit
     count fields are hidden (`SHOW_BREAKPOINT_EXTRAS`, the owner's choice of the
     twenty-fourth pass), so none of these can be set from the tool for any adapter; the
     owner kept it so on 2026-12-22.
   - **Rung 5 built** 2026-12-22 on `lane/dotnet5` ("Rung 5: build"): the solution and
     project files as the sixth build tool (the new crate `weep-dotnet`, the row `msbuild`),
     read as text with no MSBuild evaluation: `.sln`, `.slnx` and `.slnf`, projects with
     their frameworks, packages and references; Build, Rebuild, Clean, Restore and Pack as
     WEEP's `weep.dotnet-build` rows, Fleet's `dotnet/solution/*` and the three
     active-solution ids (`weep.dotnet.solution`); MSBuild's lines in Problems; every
     composed line with `--no-restore` and MSBuild's NuGet SDK resolver switched off where
     a project names an SDK that is nowhere on the machine (D.12, found by experiment); a
     Restore link on a not-restored notice; NuGet help in project files behind
     `weep.nuget.registryLookups`, nuget.org alone; coverage through coverlet's collector.
     Tested against SDK 10.0.404 offline.
   - **Rung 6 built** 2026-12-22 on `lane/dotnet6a` and `lane/dotnet6b` (the two "Rung 6"
     sections), Rider's own, eight items: IL and decompiled C# of the file's types through
     `ilspycmd` after a build; a stack frame's place in a run's or a test's output as a
     link; Paste JSON as Classes; the jump between a test and the tested code
     (`weep/goto-test`, any language's); F# Interactive on `dotnet fsi` in the console's
     form; EF Core's eight commands as actions (a build, then `dotnet-ef --no-build`); the
     tool "NuGet Packages" on `dotnet list package` (vulnerable, deprecated, outdated),
     behind the same lookups key; a quick fix's preview over every file its edit reaches.
   - **Joined and closed** 2026-12-22 on `lane/dotnet-int` ("The join"): the three lanes one
     tree; one lookups key, accessor and sources rule for the package help and the
     packages' check; "Check Packages" on the build tool's solution and project rows; the
     check and EF Core's projects by the active solution; the resolver's guard on every
     composed `--no-restore` line; one folder, `tools/<tool>`, and one routine for a .NET
     tool installed on a click (`ilspycmd`, `dotnet-ef`); the Restore link on a test run's
     and the IL view's not-restored words. Windows type-checked from Linux; the quiet test,
     what was seen in both skins, what is left and the choices for the owner are in "The
     join". macOS and Windows: `docs/platform-checks.md`.
   - **What was left, taken up** 2026-12-24 on `lane/dotnet-left` (that section).
5. **Python** (PyCharm; L). The first pack where the interpreter is a choice
   per workspace. The servers and the adapter are ones PyCharm runs too.
   - **Built to rung 4** on 2026-12-13 on `lane/python` (`docs/python.md`),
     in four lanes and the wiring; no probe of PyCharm, so nothing of it is
     taken, the forms Fleet's (`python`, `python-tests`,
     `python.interpreters`, `python.extraPaths`). Rung 0: tree-sitter-python
     on Fleet's keys, measured against Fleet; symbols, folds, inheritance
     marks, `complete-statement`, Enter's indent after `:`. Rung 1:
     basedpyright else Pyright, and Ruff's server beside it (lint, fixes,
     the formatter), installed on a click through npm and, a second manager,
     uv. Rung 2: the interpreter as the third `weep-toolchain` kind (the
     workspace's venv, uv, pyenv, conda, `PATH`; `.python-version` and
     `requires-python`), every Python process under it; Fleet's two types
     run; the main guard's icon. Rung 3: pytest and unittest through
     reporters of WEEP's own on the web pack's protocol, the gutter's icons
     from the tree. Rung 4: debugpy on its pipes, its child processes as
     child sessions, attach by pid. Tested against the real tools.
   - Rung 5 built on 2026-12-20 (`lane/py-help`, `lane/py-build`): the
     build tool `pyproject` (the project, its installs, extras and groups),
     Coverage, and `pyproject.toml` and requirements files' help over PyPI
     while `weep.pypi.registryLookups` is on.
   - The quiet test as scenes (2026-12-20, `docs/python.md`, "What makes the
     tools show"): 51 scenes against `a66dd73` with basedpyright, Pyright,
     Ruff, uv, gdb and a Python with pytest, pytest-cov, coverage and debugpy
     on `PATH`, 368 shots a build, 334 the same to the pixel, the 34 others
     the Plugins tab's new bundled row and the harness' noise; both builds
     start the same programs in every scene, none of the pack's. The Fleet
     fixture with a `pyproject.toml` and a `requirements.txt` and no Python
     file shows and starts nothing of it, the same to the pixel as
     `a66dd73`, and asks no registry. `quiet.py` no longer counts a missed
     `PATH` lookup that strace split in two as a program (the earlier
     passes' random `rustup`).
   - **Closed on Linux** 2026-12-22, by three lanes (`py-env`, `py-proj`,
     `py-repl`) and one to join them: Poetry's, pipenv's, PDM's and Hatch's
     environments with Fleet's `poetry.executable`, `pipenv.executable` and
     `conda.executable`; `python.terminal.activateVirtualEnv` (the
     environment's variables and `PATH`, no `activate` sourced);
     `python.extraPaths` and `python.useCommonExtraPaths` to the type
     checker, Ruff and Coverage; discovery run again when an interpreter
     is gone; Poetry, PDM and Hatch in the project's tree with their own
     installers on a click and run icons in `pyproject.toml`; WEEP's own
     `weep.python-attach` with `pathMappings`, debugpy into WEEP's folder
     on a click; PEP 508 markers in the manifest help; Fleet's Python REPL
     (`python/console/*`) as a console of WEEP's own on the new crate
     `weep-repl` (Fleet's own could not be seen: it needs the IntelliJ
     backend). In the common code: build choices kept per build tool,
     exception filters each their adapter's, the Debug tool's session
     icon by the row's language. The quiet test over 52 scenes against
     `bfc6518` starts the same programs and no Python process.
   - Left: macOS and Windows (it compiles for Windows;
     `docs/platform-checks.md`, "Python"), and the small items in
     `docs/python.md`, "Left".
6. **Go** (GoLand; M). Built to rung 5 on 2026-12-22 (`docs/go.md`), with
   no probe of GoLand: the forms are Fleet's. One lane for the plan and
   rungs 0 and 1, three in parallel for the rest, one to join them.
   - The pack `go` with rows for Go, `go.mod`, `go.work` and `go.sum`
     (tree-sitter-go and three vendored module-file grammars, colours
     measured against Fleet); gopls once a workspace; the Go SDK as the
     fifth toolchain kind, found from files, with the `go.mod` and
     `go.work` pins; Fleet's `go` and `go-test` rows, run icons on
     `func main`; `go test -json` in the Tests tool with subtests under
     their test (`TestPath::within`, the common seam's "a test that is
     also a container"), coverage from `-coverprofile`; Delve over DAP
     (a package, its tests, a built program, attach by pid and to a
     headless Delve with WEEP's own `weep.go-attach`, big containers
     paged); the build tool `gomod` (the new crate `weep-gomod`) with
     `go build` and `go vet` findings in Problems, and `go.mod` help
     over the module proxy behind `weep.go.registryLookups`.
   - The network (decision 12, confirmed by the owner on 2026-12-22,
     with a database connection's missing `ssl` meaning `prefer` and a
     debug session's icon going by its row's language): what WEEP starts by itself runs under `GOPROXY=off` and can
     fetch nothing; a run, a test or a debug session the user clicks
     keeps the user's own `GOPROXY`; all under `GOTOOLCHAIN=local`.
     `docs/go.md`, "For the owner", lists the other choices confirmed with it
     (gopls and Delve installed `@latest`, their lookup orders, `go env`
     never run, the noun "SDK").
   - In the common code: a closed window detaches an attached session
     and terminates a launched one, for every adapter; a build tool's
     text lines into Problems; Run with Coverage in the row's own folder.
   - Tested against Go 1.26.10, gopls 0.22 and Delve 1.26.3; seen in
     both skins; the quiet test over 58 scenes against `bfc6518` starts
     the same programs and nothing of Go; a module without a `.go` file
     shows and starts nothing until `go.mod` is opened, when gopls
     starts (decided in `docs/go.md`).
   - Left: `docs/go.md`, "Left" (the `go.mod` help not seen on a screen,
     Fleet's `go.imports`, rung 6); macOS and Windows not run.
7. **Java and Kotlin** (IntelliJ IDEA; XL). Probed, planned and built to
   rung 5 on 2026-12-22 (`docs/java.md`): one lane for the probe of IDEA
   2026.3, the plan, the list of what will be missing and rungs 0 and 1,
   one for the JDK, four in parallel for the rest, one to join them.
   - The pack `jvm` with rows for Java, Kotlin, Kotlin scripts, Groovy
     and `.properties` (tree-sitter-java and -properties from crates.io,
     Kotlin's and Groovy's grammars vendored compact; colours measured
     against Fleet); Eclipse JDT LS for Java and JetBrains' `kotlin-lsp`
     for Kotlin (the user's own install, partly closed, never fetched by
     WEEP), each once a workspace; the JDK as the sixth toolchain kind
     (the version managers' folders, Gradle's and IDEA's downloads,
     `JAVA_HOME`, Fleet's `java.runtimes` and `choose-jdk`, the pins from
     `.sdkmanrc` to Gradle's toolchain), the chosen one given to JDT LS,
     which itself runs on a JDK of 21 or later; Fleet's `gradle`, `maven`,
     `maven-run` and `java-source-run` rows, run icons on a `main` (in a
     Gradle project through an init script of WEEP's own in Fleet's
     `initScripts`); Gradle's test tasks read live through an init script
     and Maven's Surefire from its console and reports in the Tests tool
     (JUnit 4 and 5, TestNG, `kotlin.test`), one test by filter, coverage
     from JaCoCo through either; Microsoft's java-debug inside JDT LS
     (the first adapter reached through a language server,
     `DebugPlan::Server`: a main class or source file launched, a Gradle
     or Maven row run with `--debug-jvm` or `-Dmaven.surefire.debug` and
     attached to, WEEP's own `weep.jvm-attach`, hot code replace); Gradle
     and Maven as the seventh and eighth build tools (the new crates
     `weep-gradle` and `weep-maven`, both on one language's row through
     the pack format's `more_build_tools`), their compilers' lines in
     Problems, and help in `pom.xml`, Gradle's scripts and version
     catalogs over Maven Central behind `weep.maven.registryLookups`.
   - The network, one rule (`docs/java.md`, "The network"): what WEEP
     starts by itself, the two servers and the Gradle daemons under them,
     resolves no host name (`-Djdk.net.hosts.file` in `JAVA_TOOL_OPTIONS`,
     lifted by the user's own `weep.jvm.network`), and its daemons are
     listed in WEEP's cache so that a user's build never meets one; a
     run, a test, a debug session or a tree's row the user clicks keeps
     the user's network. One rule too for which Gradle or Maven starts:
     the project's wrapper only once its distribution is downloaded.
   - In the common code: a debug session started by a language server's
     command (`DebugPlan::Server`) and one attached to once a port is
     listened on (`Then::Port`); a server row's `bundles` and
     `network_key`; a row's several build tools.
   - Tested against OpenJDK 21, Gradle 8.14.4, Maven 3.9.12, JDT LS 1.58,
     `kotlin-lsp` 271 and java-debug 0.53.1 and 0.53.2, every real-tool
     test without a network; seen in both skins; the quiet test over 59
     scenes against `bfc6518` starts the same programs and no JVM; a
     `pom.xml` or a `build.gradle` without a `.java` or `.kt` file shows
     and starts nothing.
   - Left: `docs/java.md`, "The join", "Left" and "For the owner" (49
     choices made with the owner away: the Kotlin server, imports that
     run build scripts by default, the wrapper rule, the pinned
     java-debug jar); Kotlin has no debugger; the Kotlin server needs a
     downloaded wrapper to read a Gradle project offline; rung 6 is
     candidates only; macOS and Windows not run.

**Services** (L: Docker under Fleet's `docker/*` ids, an HTTP client) goes
beside the web pack, where it is used most. The HTTP client is built
(`lane/http-client`, 2026-12-24, `docs/http.md`: the crate `weep-http`, the
pack `http`, a `weep.http` row per request run by WEEP as its own launcher
into a run tab; response handler scripts, cookies and history are out);
Docker is built too (`lane/docker`, 2026-12-27, `docs/docker.md`: the crate
`weep-docker` over the `docker` program, the Docker tool, Fleet's
`docker-build`, `docker-run` and `docker-compose-up` rows, the pack
`docker`; macOS and Windows not run). **YAML** is a pack beside them (`lane yaml`, 2026-12-27,
`docs/yaml.md`: the grammar, Fleet's colours, yaml-language-server kept from
the network and from files outside the workspace; rungs 0 and 1). **Shell**
is another (`lane/shell`, 2026-12-27, `docs/shell.md`: Bash, fish and
PowerShell with Fleet's colours, bash-language-server on Bash; no server for
the other two; Zsh a pack of its own, hosted by weep.cc and not bundled). C and C++ (CLion), PHP and Ruby
are not in the order; PHP and Ruby wait for an install to probe.

**C and C++, rungs 0 to 5** (rungs 0, 1 and 4 a contribution, pull
request 5, 2026-12-10; rungs 2, 3 and 5 the `cc` lane, 2026-12-14, on
`lane/cc`; `docs/c-cpp.md` is the user's page). No probe of CLion exists or
can be made, so nothing of that IDE was taken: every form is Fleet's where
Fleet has one (`lsp.clangd.arguments`) and WEEP's own otherwise
(`docs/weep-ids.md`, "C and C++"). Rows in the table, CMake a third build
tool in a crate of its own, two runners behind the test seam, and app code
only where a seam had no place for it.

- Rung 0: tree-sitter-c and tree-sitter-cpp (MIT) on the grammars' stock
  highlight queries (C++'s after C's, so its patterns have the last word)
  through the capture table every grammar uses, folds, brackets, comment
  marks, the symbols (`weep-syntax`'s `cc`: types, functions, methods,
  operators with the conversion ones, fields, enumerators, namespaces,
  aliases, a file's or a namespace's variables and constants, macros but
  for an include guard's name, also inside templates, `extern "C"` and
  `#if`; a member defined outside its class is a method under its class
  in the Symbols tool when the file declares the class, the class's own
  declaration of it in no list so Goto lands on the definition; macros
  shown in the tool and the kinds `Variable` and `Constant` are WEEP's
  choices, Fleet's C tool unseen) and `complete-statement`. Fleet's
  colours where the stock queries differ from them are patterns laid
  after the queries (`docs/fleet-probe.md`, "C and C++: the colours of a
  file"), and the two languages have file icons of WEEP's own. Their syntax errors
  are not problems: the text is parsed without the preprocessor, so a
  macro before a declaration reads as an error. `.h` is C; `.C` and `.H`
  are C too, extensions being matched without regard to case.
- Rung 1: one `clangd` row for both languages, on `PATH`, started once a
  project root by its markers (`compile_commands.json`,
  `compile_flags.txt`, `.clangd`, `CMakeLists.txt`), else at the workspace.
  Optional, so a missing clangd is said once on a machine as information,
  with no install line: no package manager installs it into a folder and
  WEEP downloads none. `lsp.clangd.arguments`, Fleet's own key
  (`tools/fleet-probe/out/settings.txt`), adds process arguments, from the user's own settings alone
  (rule 4: a cloned repository's `.fleet/settings.json` names nothing WEEP
  runs). Tested against clangd 21 on Linux (`live.rs`).
- Rung 4: a `command` row is debugged by lldb-dap as before; the rows name
  it as their adapter, so the native debugger's tools stay beside a web
  language's when a C or C++ file is present. No run type of their own.
  An attach from a workspace without a Rust file asks the attached LLDB
  once whether the program has a Rust compile unit, and only on a yes
  looks up a toolchain (that of WEEP's working directory, the start
  naming no folder) and loads Rust's formatters; a Rust program stripped
  of its debug information answers no. On Windows a launched program is
  handed WEEP's own `PATH` when lldb-dap's was extended by `lldb-python`
  (compiled and run nowhere but CI).
- Rung 5, the build tool (`crates/weep-cmake`; `docs/c-cpp.md`, "CMake
  projects"). CMake is a row of the table of its own (`CMakeLists.txt` and
  `.cmake`, no grammar, `#` comments): its files make it present, not C's
  or C++'s, so a C file alone brings no CMake tool and a `CMakeLists.txt`
  alone brings no clangd. `CMAKE` is the third `BuildTool` (cargo's and
  npm's the first two; `pack::build_tool_named` looks in `weep-cmake`
  last). The project is read from files only: the presets
  (`CMakePresets.json`, `CMakeUserPresets.json`, with `inherits`,
  `include`, conditions and `binaryDir`'s macros) and CMake's file API
  reply in the build folder (WEEP's own client query, `client-weep`, and
  the reply's code model whoever asked: the targets of each configuration
  with their kinds, sources, artifacts, the line that declared each and
  what each links). The tree: the project, its configure and build presets
  as check boxes (and the "⋯" menu's presets), its targets by kind
  (programs, test programs, libraries, custom targets) with Run, Debug and
  Build, and a CTest row; before the first configure, the project and its
  presets with Configure. **The build folder** is decided from files
  (`weep_cmake::folder`): the chosen (else the first visible) configure
  preset's `binaryDir`; else a folder at most three levels below the
  project configured for it (`build` first, then the newest); else WEEP's
  own `build` beside the top `CMakeLists.txt` (CMake Tools' default and
  clangd's own search place), `build-weep` where a `build` holds something
  else. **CMake runs only on the user's act**: WEEP itself is the launcher
  (`--weep-cmake`, called first thing in `main`), one process that writes
  the query, configures where the folder has no reply (`--preset`, else
  `-S -B` with `CMAKE_EXPORT_COMPILE_COMMANDS` on, and in a new folder of
  WEEP's own Ninja when it is on `PATH`, on Windows only in a developer
  prompt or with `CC`/`CXX` set, and the `Debug` build type for a
  single-configuration generator), builds, then runs; the tool reads the
  projects again after a CMake row's run (`pack::reads_projects_after`).
  A build's compiler lines (GCC's and Clang's `file:line:col:`, MSVC's
  `file(line,col):` with MSBuild's `[project]` taken off) and CMake's own
  `CMake Error at file:line` go to the Problems tool, read from the run
  tab's text (`pack::text_messages`, `weep_cmake::messages`), with the
  sources `compiler` and `cmake`. clangd finds `compile_commands.json` in
  `build/` itself; a preset's folder elsewhere is handed to it as
  `--compile-commands-dir` unless the user's `lsp.clangd.arguments` names
  one (`pack::server_arguments`). Manifest help: none (CMake has no
  registry).
- Rung 2, running. WEEP's own run types `weep.cmake` (a target, or the
  executable that compiles a `file`; `action` run, build or configure;
  `project`, `preset`, `buildPreset`, `config`, `args`) and `weep.ctest`
  (`docs/weep-ids.md`), resolved in `weep_run::cmake` to the launcher's
  call; the run tab shows the CMake commands they stand for. Run icons on
  `add_executable` and `add_test` lines (`BuildTool::places`, a small
  reader of CMake's syntax) and on a source's top-level `main`
  (`workspace/main_icons.rs` with `pack::program_launch`: the executable
  target the reply says compiles the file, before a configure the file
  itself; the document's server slot, which clangd never fills). A
  `weep.cmake` row is debugged by lldb-dap: the launcher builds and names
  the executable in cargo's `compiler-artifact` message, so the debugger's
  build path takes it unchanged (`DebugBuild::rust` false: no cargo
  variables, no Rust formatters). **No toolchain kind**: the compiler is
  the one CMake finds or the compilation database names, so the toolchain
  item shows nothing for C, C++ or CMake (decided; a kind would only
  restate `CC`/`CXX`).
- Rung 3, tests (`weep_run::testing::cc`, the lane's subagent). Two
  runners behind the seam: `test-binary` on `weep.cmake` rows (GoogleTest
  and Catch2 told apart by the program's arguments, by what the target
  links in the reply, before a configure by the file's includes; gtest's
  text live and its JSON report for places and messages, Catch2's XML
  reporter streamed; listing, rerun failed by `--gtest_filter` or Catch2's
  test spec, a failed assertion's file and line with both sides of an
  equality, MSVC's `file(line):` too) and `ctest` on `weep.ctest` rows
  (CTest's result lines live, `--output-junit` for each test's output,
  `--show-only=json-v1` to list, rerun failed by an anchored `-R`, the
  plain output as the fallback before CTest 3.21). The launcher's
  `##weep-cmake: built` line ends the build's part of a test run. The
  gutter: `weep_syntax`'s `cctests` reads `TEST`, `TEST_F`, `TEST_P`,
  `TYPED_TEST`, `TYPED_TEST_P`, Catch2's `TEST_CASE`, `SCENARIO`, the
  template cases, `SECTION` and `GIVEN`/`WHEN`/`THEN`, and the file's
  includes; the C++ row's runner on `weep.cmake` makes each a row of the
  file's project, narrowed by the framework's own filter. Coverage: below
  ("What was left").
- The cheap items of the "Not there" list. clangd's
  `textDocument/switchSourceHeader` as `weep/switch-source-header` (Fleet
  has no id; in Goto's Actions only where a language present has clangd,
  `pack::SERVER_ACTIONS`; no chord). Inactive regions needed nothing: a
  client that declares no `inactiveRegionsCapabilities` (WEEP) gets them
  from clangd 21 as `comment` semantic tokens, which WEEP already paints
  in the comment's colour (checked in `live.rs`). A `.h` is C++ where its
  folder holds a C++ source of its name and no C source of it, or C++
  sources and no C source at all (`weep_lang::header_is_cpp`, read when a
  document opens, `weep_syntax::Language::from_file`): a C project's
  folders hold C sources or headers alone, so its headers stay C. The
  id sent to clangd stays `c` (clangd reads a header by its compile
  command, not by the id).
- Tested against the real tools on Linux (2026-12-14): CMake 4.1.6, Ninja
  1.13.2, GCC 15.3, GoogleTest 1.17.0, Catch2 3.14.0, clangd 21.1.8
  (`weep-cmake`'s `tests/real.rs` through its own `weep-cmake-launcher`;
  `weep-run`'s `cc::` tests; `weep-lsp`'s `live::clangd`), each skipping
  with a message without them. Seen in the running app (`xprobe.py`,
  release build, a fixture of a C library, a C++ program and a GoogleTest
  target): the run icons of a `CMakeLists.txt`, a target run from its icon
  (WEEP's own `build` configured with Ninja, built, run), the CMake tool
  before and after the configure, the build's warning in the Problems
  tool beside clangd's, `main`'s run icon named by its target, a test run
  from its `TEST` icon in the Tests tool with the failed assertion's
  place and values, a target debugged from `main`'s icon (built, lldb-dap
  launched, stopped at a breakpoint in `main` with its frames),
  Switch Header/Source from `geometry.c` to `geometry.h`, the `#if 0`
  lines in the comment's colour. Not seen: macOS and Windows (nothing of this ran there; MSVC's lines and `.exe`
  artifacts are unit tests; for Windows it compiles and its unit tests
  pass under Wine, 2026-12-20, `docs/platform-checks.md`).
- **The quiet test** (2026-12-14, `tools/fleet-probe/quiet.py`, the
  branch's release build against the commit it started from, `a847f75`,
  both release; no Fleet shots, so the two builds compared with each
  other): 45 scenes, 394 shots a build, 365 the same to the pixel. The 29
  others are the fixture's folder name in the terminal's prompt and a
  tooltip (`b0-176` against `b1-196`), the attach dialog's process list,
  a caret's blink, and in `settings-live`'s light shot rust-analyzer's
  semantic colours and a gutter mark come in one build's shot and not yet
  in the other's: none is C's, C++'s or CMake's. Under an execve trace
  both builds start the same programs (cargo, rustc, rust-analyzer, git,
  the shells), `rustup` once more in one scene of each; neither starts
  `cmake`, `ctest`, `ninja`, a compiler or clangd. With `pack.rs`' tests
  of the presence functions (`cmake_is_c_and_cpps_build_tool`: a C file
  alone brings no CMake tool, type or Tests tool, a `CMakeLists.txt` no
  switch action), this is rule 4, measured.
- Not there: a template parameter's colour where it is used (Fleet
  leaves it plain); in the symbols a qualified function whose class or
  namespace the file does not declare is told as a method, and overloads
  declared without parameter names pair with their definitions by count;
  a CMake grammar (CMake's files are plain text with `#` comments);
  clangd's AST view; an install of clangd; coverage with MSVC and
  clang-cl; `catch_discover_tests`' names matched to their source lines
  (a Catch2 listing would give them, as GoogleTest's does); clangd is told
  of a preset's folder when it starts, so after the first configure Smart
  Mode has to be restarted for its flags. On macOS CI's tests ran for rungs 0,
  1 and 4 (the clangd test failed there and was mended, not run again);
  on Windows every rung compiles (from Linux, `tools/windows/cross.sh`) and
  the gpui-free crates' tests pass under Wine (2026-12-20; the real tools'
  skip), nothing has run on Windows itself; with Visual Studio's generator
  CMake writes no `compile_commands.json`, so clangd likely has no flags
  there (to be seen); `docs/platform-checks.md` lists what to look at.

**C and C++: what was left** (2026-12-27). Four items of the "Not there"
list above.

- A CTest test's debug row no longer asks `ctest --show-only` on the main
  thread. The tool asked it at every frame while such a test was selected
  (to know whether Debug is enabled), not on the click alone. A runner now
  says so in its own field (`Runner::debug_ask`, beside `debug_one`, which
  starts nothing): the click asks on a worker thread for at most 20 s
  (`weep_run::ask`), the tool says that it asks, a failure is a
  notification, and another row, run or debug session gives the question up
  and stops `ctest`.
- Fleet's `lsp.clangd.compilation.databases` (`weep_cmake::databases`,
  `workspace/smart/databases.rs`). Its form is from Fleet's own
  documentation in the inventory; what a relative path is against is not
  said there (the workspace folder, WEEP's choice). One file is given to
  clangd as its folder, several are joined in WEEP's cache on a worker
  thread before clangd starts. A workspace's list reaches only files inside
  the workspace; it adds no argument but the folder.
- Coverage (`weep_cmake::cover`, `weep_run::testing::cc::cover`): the
  common `Coverer` for `weep.cmake` test programs and `weep.ctest`. An
  instrumented build in `<build folder>-weep-coverage`, the user's folder
  only read; the flags come in through `CMAKE_PROJECT_INCLUDE`, so presets
  and every generator work; GCC's result through `gcov`'s JSON, Clang's
  through `llvm-profdata` and `llvm-cov`'s lcov. A tool that is missing or
  of another version than the compiler is said with what installs it, MSVC
  and clang-cl are refused by name.
- Catch2's sections are rows inside their case (`TestPath::within`), with
  their own result, failure, place and debug row. CTest's names of
  `gtest_discover_tests` are matched to the program's own by the test's
  command, and go to the `TEST` line (`weep_cmake::discovered`).
- Found on the way: a test run that configured the project did not have the
  CMake tool read its targets, as a run tab's end does. It does now.
- Tested against the real tools on Linux: CMake 4.1.6, GCC 15.3 with gcov,
  Clang 21.1.8 with LLVM's tools, GoogleTest 1.17.0, Catch2 3.14.0. Seen in
  the app (`xprobe.py`, release build, a project with presets, GoogleTest,
  Catch2 and CTest): coverage of all tests through the first preset with
  GCC, its marks in the editor and the failed test's name in the tool; the
  CTest row in the Tests tool, a discovered test's row going to its `TEST`
  line, the same test debugged to a breakpoint in its body, the
  notification where `ctest` no longer lists it; Catch2's sections nested;
  two databases joined for clangd from a workspace's settings; in the tui
  skin the CTest and Catch2 runs, coverage, and the CMake tool's targets
  and presets, the other preset chosen. Unit-tested or tested against the
  tools only: Clang's coverage, the question's time limit and "Asking for
  the test's command..." (CTest answers too fast to see it), a section
  debugged. Nothing of it ran on macOS or Windows.

**jig, rungs 0 to 2** (2026-12-13; rung 2 on 2026-12-27). jig is a command runner of the
owner's (its own repository, beside this one); its files are `jigfile`,
`Jigfile`, `.jigfile` and `*.jig`. Rungs 0 and 1 are rows in the table and
no app code; no IDE has jig, so nothing was probed.

- Rung 0: tree-sitter-jig (MIT), the grammar kept in jig's repository
  (`editors/tree-sitter-jig`, with an external scanner for the two places
  where a newline matters: a recipe's header end and its indented body),
  copied whole into `crates/tree-sitter-jig` and built from there; its
  highlight query on the capture table every grammar uses: keywords,
  comments, strings and backticks, a recipe's name as a declaration and a
  dependency as a call, parameters and flags, types, attributes as
  metadata, the `{{…}}`, `{{{…}}}` and `{{--name}}` interpolations in
  strings and bodies. A body's script is plain text (no shell grammar is
  bundled); the symbols are recipes (with their parameters), aliases,
  variables and modules. Its syntax errors are not problems: the grammar is
  looser than jig's parser, and the server says what is wrong. Tested with
  the randomized reparse and highlight tests every grammar has
  (`tests/trees.rs`) and `tests/jig.rs`.
- Rung 1: one `jig` row, `jig --lsp` on `PATH`, once a workspace (it
  finds each file's root jigfile itself, unsaved documents included).
  It publishes jig's own load errors and warnings and nothing else: no
  completion, hover or navigation. Optional, so a missing jig is said
  once on a machine as information, with no install line. Loading
  evaluates only constants: no recipe and no backtick runs while a file
  is checked. Tested in jig's repository against the real binary.
- Rung 2, running (`crates/weep-jig`, no gpui). jig is a `BuildTool`: a
  tree of each jigfile's groups, modules and recipes, in the order and with
  the summaries of `jig --list`, private recipes left out; run icons on the
  recipes of a jigfile (`places`) and of its modules and imports
  (`pack::file_places`), private ones too; the listed recipes in the Run &
  Debug popup (`offered_runs`), of the first 8 jigfiles. All start WEEP's
  own `weep.jig` row (`docs/weep-ids.md`), written into run.json on Edit.
  - Reading runs nothing: WEEP reads jigfiles with its own tree-sitter
    grammar and starts no `jig`, so the tree and icons show without jig
    too. (jig's own `--list`, `--dump` and `--lsp` evaluate constants
    alone, by its source and by a jigfile whose every backtick and recipe
    would leave a file; `--dry-run`, completion and a `choices(…)` check
    can run commands, and WEEP calls none of them.) The live tests hold
    the reading against `jig --dump`.
  - A recipe runs from its root jigfile's folder, `--file` said only where
    jig would find another; a module's recipe is `db::migrate` of the root
    that reaches it, and jig itself runs it in the module's folder. A
    `*.jig` file no jigfile above it reaches is its own root.
  - A recipe with a parameter that has no default asks for its arguments
    in WEEP's prompt, the usage line under the field (`pack::run_asks`);
    they go to that run and its Rerun. A `[confirm]` recipe, or one that
    depends on one, asks in Fleet's confirm dialog with the recipe's own
    question, Cancel focused, at each start and each Rerun, since jig
    refuses to ask where there is no terminal; `yes` in the row answers.
  - The icon `weep/file-jig`, `j` in the tui skin.
  - Tested: plain tests, live ones against the real `jig` (skipped without
    it), `pack.rs`' that nothing comes without a jigfile. Seen on Linux in
    both skins (`xprobe.py`): icons, tree, popup, prompt, confirm. In the
    fleet skin alone: an empty answer refused, Edit, Rerun asking again,
    a module's run in its folder, and a folder without a jigfile showing
    nothing of jig. In the tui skin alone: a start from the tree, and a
    saved module read again.
- Not there: the body's shell highlighted (it would need a shell grammar,
  and a body may be any interpreter's); a terminal for `[interactive]`
  recipes (a run tab is none); completion of arguments (jig's own may run
  commands). A run reads the file on disk, as jig does, not unsaved text.
  A module changed by another program is read again at Refresh. A row
  started by another's `dependsOn` is asked nothing: jig says what it
  lacks. Arguments show in the run tab's command line, a secret too.

### When a phase 2 milestone ends

- The library side is a gpui-free crate tested against the real server,
  adapter or tool, as every crate is now.
- Every id of WEEP's own is in the ids table; every new constant is listed
  as an estimate in `docs/fleet-probe.md`.
- Each surface has been looked at on a screen, in both skins, and the
  milestone's document says what was seen and what is left.
- **The quiet test:** on the Fleet fixture, with no file of the new
  language, every Fleet scene still passes `compare.py` and no process the
  Fleet base does not start is started. This is rule 4, measured.
- The pack's document lists what is out and why.

### Later or never

~~Vim mode~~ (built as `weep-vim`, beyond Fleet's plugin: mappings, a vimrc, IdeaVim's emulated plugins; `CLAUDE.md`'s layout), ~~Helix mode~~ (built as `weep-helix` at the owner's ask, a deliberate departure: Fleet has none; `docs/helix.md`), ~~Markdown preview and the
`markdown/*` actions~~ (ported after M10, `docs/fleet-probe.md`, "Ported
leftovers: markdown-port"), ~~spellchecker~~ (ported with WEEP's own autocorrect at the owner's
ask, `docs/fleet-probe.md`, "The spellchecker"), SSH and WSL
workspaces, a profiler's flame graph, Jupyter notebooks, TextMate grammars
as a fallback for languages without a tree-sitter one; never: collaboration,
AI, Toolbox, a plugin marketplace, surveys, Android, MPS, game engines.

## Working order inside a milestone

1. Run `inventory.py` and `coverage.py -v` for the milestone's groups; the
   missing lists are the task list.
2. Probe first (`docs/probe-plan.md`), record the values in
   `docs/fleet-probe.md`, add a compare scene.
3. Build the surface reading only Fleet keys (the lint in the probe plan
   rejects hard-coded colours).
4. Run the scene comparison; fix the constant, not the comparison.

In phase 2 the order is the same with other sources: Fleet's inventory first
for an id or key Fleet already has, then the probe of the IDE
(`docs/probe-plan.md`, "Probing the IDEs"), then the library crate against
the real tool, then the app, then the quiet test.
