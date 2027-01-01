# Ids of WEEP's own

Fleet's action ids and settings keys are WEEP's, verbatim (`CLAUDE.md`, "Ground rules").
Where Fleet 1.48 has no id or key for something WEEP does, the id is WEEP's own: an action
under `weep/`, a settings key under `weep.`. No Fleet id or key starts with either. This is
every one of them, whatever language or milestone it came with (moved here from
`docs/rust-tools.md` in M11, when a second language began to add rows).

Fleet's keymap has no chords for WEEP's own actions. WEEP's bundled
`assets/keymap/default.json` binds `weep/maximize-editor` and the bookmark digits.
In SQL editors it also binds `weep/database/run`. The data grid has its own keys in
`data_grid.rs`. For each preset, WEEP reads the IDE's default chords for WEEP's own
actions from a file in Fleet's keymap format,
`crates/weep/assets/keymap/<preset>-weep.json` (only `intellij-weep.json` so far, from
RustRover's default keymaps: `$default` for Windows and Linux, "Mac OS X 10.5+" for macOS),
loaded by `weep-keymap` like any Fleet keymap. `Keymap::merge_preset` (`weep-keymap`,
tested) binds each of its chords only where the preset leaves it free on that platform: no
binding of Fleet's preset file holds it, and no binding of Fleet's own keymap does but those
of actions the preset binds elsewhere; such a moved binding is dropped, not left behind. With
no preset file in WEEP's `keymaps/` folder, none of them is bound.

One row per id: the id, what it does, why Fleet has none. A milestone that adds an id adds
its row here before it ends (`docs/roadmap.md`, "When a phase 2 milestone ends"), and Fleet's
inventory (`tools/fleet-probe/out/`) is searched first: an id Fleet has is never given a
`weep/` twin.

## The workspace's own folder, `.weep`

A workspace's own files are in `.weep/`, WEEP's folder, beside Fleet's `.fleet/`, which WEEP
reads and never writes (`crates/weep-folder`, tested):

- **Per file**: a file is read from `.weep/<name>` when that exists, else from `.fleet/<Fleet's
  name>`.
- **Writes** go to `.weep/<name>` alone, the folder made as needed. As WEEP edits what it read,
  the first write of a file read from `.fleet/` carries it forward, and from then on `.weep/`'s
  shadows Fleet's. A file WEEP would take away (a settings file left with no key) stays, saying
  nothing (`{}`), while Fleet's would otherwise show again. Nothing in `.fleet/` is created,
  changed, renamed or deleted.
- **Edit buttons** (Edit Run Configurations, "Edit in settings.json" in the workspace scope, Open
  Connections File) open the `.weep/` file, the one a write goes to; where only Fleet's exists,
  its text is copied to `.weep/` first (comments and layout kept), so Fleet's is never edited in
  place.
- **Watched in both places**: settings, the project dictionary and the connections are read
  again when either place changes, a `.weep/` file appearing over Fleet's included.
- **Special cases** treat both folders alike: their files ask no optional language server
  (a JSON server for `run.json`), and the gutter's run icons show in either `run.json`, the
  rows run being those of the one read.

| `.weep/` | read over | Holds |
|---|---|---|
| `settings.json` | `.fleet/settings.json` | The workspace's settings, Fleet's format |
| `run.json` | `.fleet/run.json` | The run configurations, Fleet's format |
| `project-dictionary.txt` | `.fleet/project-dictionary.txt` | The spellchecker's project dictionary |
| `connections.json` | `.fleet/weep.connections.json` | WEEP's database connections (below) |
| `connections.local.json` | `.fleet/weep.connections.local.json` | Their per-user part |

The names drop the `weep.` that Fleet's folder needed; the formats and keys inside are
unchanged. The user's own settings are not part of this: Fleet's user file is read only, and
WEEP's config folder is WEEP's.

## The base

| Id | Kind | Does |
|---|---|---|
| `weep.skin` | setting, `"fleet"` or `"tui"`, default `"fleet"` | How WEEP draws itself: Fleet's look, or a terminal's on a grid of character cells (`docs/tui-skin.md`). Fleet has one look |
| `weep.editor.highlightStyle` | setting, `"vscode"` or `"fleet"`, default `"vscode"` | How the editor highlights what the caret is on, the user's choice of VS Code's over Fleet's (2026-12-19). `vscode`: the word at the caret boxed (`identifier.underCaret`) with its other whole-word, case-sensitive occurrences in any file, keywords and plain text included, and so is the word a one-word selection lies inside (all of it or a part, under the selection's match boxes; 2026-12-20, the owner's VS Code recording); a one-line selection's other matches (case-insensitive, anywhere, not past 200 chars, not only spaces and tabs, every caret's selection the same text; a vim visual selection too) boxed in `editor.selection.focused` made fainter (`SELECTION_MATCH_ALPHA`); no current-line wash while a selection is not empty. `fleet`: identifiers in code only, not on a keyword, nothing for a selection, the wash under a selection. Behaviour read from VS Code 1.149's source and bundle (`wordHighlighter`, `SelectionHighlighter`, `currentLineHighlight`); no colour or size of VS Code's taken |
| `weep.editor.currentLineHighlight` | setting, `"row"` or `"line"`, default `"row"` | What the current line's wash (Fleet's `editor.activeLineHighlightEnabled`) covers on a soft-wrapped line, the owner's choice of the JetBrains IDEs' form over Fleet's (2026-12-21, the owner's recording of RustRover). `row`: the display row a caret is on, alone, a box of its own; `line`: Fleet's, every display row of the line as one box. Both skins. Another view's wash of a line (Goto's preview) stays the whole line's. With it, the same day, a string's two quotes are boxed as a bracket pair is while the caret is beside one of them (`"`, `'` or a backtick, by the syntax tree: `weep_syntax::SyntaxTree::matching_quotes`; not a prefixed or a triple-quoted string), as the IDEs box them; no key of its own |
| `weep.scrollbar.thumb` | setting, `"wide"`, `"fleet"` or `"vscode"`, default `"wide"` | How wide the scroll bars' thumb is, the owner's request after VS Code's bar (2026-12-21; VS Code's editor thumb fills a 14 px track). `wide`: 12 at rest, as wide as a mark, and 14 under the pointer or held, which is then what takes the pointer too (`SCROLLBAR_THUMB_WIDE`, `SCROLLBAR_THUMB_WIDE_HOVERED`, WEEP's estimates); `fleet`: Fleet's measured 6 and 8; `vscode` (the owner's request of 2026-12-22, from VS Code 1.149's source): 14 at rest and under the pointer alike, square ends with corners rounded by 3 (WEEP's own, `SCROLLBAR_CORNER_VSCODE`; VS Code's are sharp), no track, a least length of 20 (`SCROLLBAR_THUMB_VSCODE`, `SCROLLBAR_THUMB_MIN_VSCODE`), and the editor's bars there while the pointer is over the editor, lingering after it leaves as after a scroll (`editor.alwaysShowVerticalScrollbar` unset is then false; `true` keeps the bar). The editor's bar and every list's that uses the same thumb; a popup's and a menu's narrower bars keep their widths and grow by the same 2 under the pointer. The editor's text wraps clear of the thumb, so a wrapped line breaks 6 px sooner than with `fleet` |
| `weep.editor.proofreadingMarks` | setting, boolean, default `false` | Typos and the proofreader's grammar and style suggestions (Harper's, `weep.harper`) mark their rows on the editor's scroll bar beside the problems' marks. Off by default, the owner's request of 2026-12-21: the bar shows the errors and warnings (and Fleet's search, caret and bookmark marks) and no more; their underlines in the text and the corner's counters stay. Fleet marks a typo's row in `problem.info`: `true` brings that back. Both skins |
| `weep.keymap.style` | setting, `"table"` or `"fleet"`, default `"table"` | How the Keymap tab (`open-keymap`) lists the keymap, the user's choice of VS Code's Keyboard Shortcuts table over Fleet's list (2026-12-19). `table`: a row per binding (a chord with its `weep.when`), per removal entry and per action with no chord, in four columns, Command, Keybinding, When (the binding's `weep.when`, else the contexts the app's table hears the action in, a list joined by commas, not a condition: an id may do something different in each) and Source (Default, the preset's name, WEEP, User); a Sort by Precedence toggle (the latest bound first: the order that decides among bindings heard in the same context, gpui preferring the deepest context under the focus before it), the search's `@source:`, `@command:` and a quoted chord, and Edit When..., Show Same Shortcuts and Copy Action ID in the row's menu (Fleet's words). `fleet`: Fleet's tab, a row per action with its chords joined by "or". Behaviour read from VS Code's Keyboard Shortcuts editor; no colour, size or picture of VS Code's taken |
| `weep.editor.corner` | setting, `"ide"` or `"fleet"`, default `"ide"` | What an editor shows at its top right, the owner's choice of the JetBrains IDEs' form over Fleet's (2026-12-20, from a live probe of RustRover: `rust-rover-probe/reports/live-corner.md`). `ide`: a counter per kind of problem the file has (errors, warnings, weak warnings, infos, the spellchecker's typos), worst first, those at nought left out, a proofreader's grammar errors, typos and style suggestions (Harper's, `weep.harper`), then Previous Problem and Next Problem buttons (`editor/go-to-previous-problem`, `editor/go-to-next-problem`, through the problems and typos together, moving the caret alone); the pointer on the counters opens a popup that says them in words, with a ⋮ (Compact View, `weep.editor.cornerCompact`) and the file's highlighting level (None, Syntax, All Problems; while WEEP runs, every view of the file alike), a click shows the Problems tool (`weep/problems/jump-to-tool`); Reload Projects (`weep/build/refresh`, with a ✕) under them while a project's manifest has changed on disk by another program's hand; nothing to count, the badge's check. They stay over the text half when a Markdown preview is to its right. A Markdown file's three layouts are toggles at the end of its split's tab row: Show Text Only, Show Text and Preview (in the split last used), Show Preview Only; Fleet's layout button under the badge is not drawn. Every split's tab row ends in a ⋮: Recent Files, Recent Locations, Go to File, Close All Tabs, Close Other Tabs, Reopen Closed Tab, Split Right, Split Down. `fleet`: Fleet's status badge and its layout button. The tui skin keeps its own forms either way. Behaviour only: the sizes are estimates (`docs/fleet-probe.md`, "The editor's corner, ide form"), the colours Fleet's tokens, the words and icons WEEP's |
| `weep.editor.cornerCompact` | setting, boolean, default `false` | The "ide" corner (`weep.editor.corner`) shows only its worst kind's icon, no numbers and no previous and next; the IDEs' "Compact View", toggled in the popup over the counters, which writes this key |
| `weep.editor.underlineTags` | setting, bool, default `true` | A markup tag's name (HTML's, also inside Markdown, a custom element's, JSX's) underlined in its own colour, the owner's request of 2026-12-21 after RustRover. Fleet underlines none: `false` is Fleet's look |
| `weep.editor.documentationZoom` | setting, number 0.5 to 2, default `1` | The documentation card's text size against the interface's, written by the card's menu ("Increase Font Size", "Decrease Font Size", "Reset Font Size"; the JetBrains IDEs' "Adjust Font Size") |
| `weep.editor.softWrapMarks` | setting, `"all"`, `"caretLine"` or `"off"`, default `"caretLine"` (the owner's choice of 2026-12-21; `"all"` before) | The marks at a soft wrap, the owner's request after the JetBrains IDEs' soft wrap indicators (2026-12-20, from a RustRover screenshot; their option "Show soft wrap indicators for current line only" is `caretLine`): a wrapped row ends in a dim arrow after its last glyph and its continuation row starts with one before its text, in `editor.whitespaceIndicator`; WEEP's own drawings (`icons/weep/wrap-end.svg`, `wrap-start.svg`), `↩` and `↪` in cells on the tui grid (where the gutter's `↪` then gives way). Decorations: the caret never stops on one, a selection neither covers nor copies one. Unless `off`, a continuation row's text starts a column further in and the wrap width loses that column (and, at the right, what the wrap's free width cannot hold of the end mark; with `editor.guideToSoftWrapBy` the rows wrap a column before the guide), in `caretLine` too, so the rows do not wrap again as the caret moves. `caretLine`: the rows of the carets' lines only. Fleet draws no marks (`editor/wrap_marks.rs`); `caretLine` is the carets' own lines, a selection's other lines showing none, as RustRover (the owner's recording, 2026-12-21) |
| `weep.editor.whitespaceInSelection` | setting, boolean, default `true` | Spaces and tabs shown inside selected text while Fleet's `editor.renderWhitespace` is off: VS Code's `"editor.renderWhitespace": "selection"`, its default, which Fleet's key has no value for (the owner's request, 2026-12-21). Fleet's dot and arrow in `editor.whitespaceIndicator`; with `editor.renderWhitespace` on, all whitespace shows as before |
| `weep.editor.dragAndDrop` | setting, boolean, default `true` | Selected text moved by dragging it with the mouse: a press on a selection holds it, a drag carries it with a caret where it would land, the release moves it (copies it with Ctrl, Option on macOS) as one undo step and leaves it selected; a press let go without a drag puts the caret there, Escape lets go. The owner's request (2026-12-21, a recording of RustRover); VS Code's `editor.dragAndDrop`, Fleet has no key. `editor/text_drag.rs` |
| `weep.html.obsoleteAttributes` | setting, `"warning"`, `"weakWarning"` or `"off"`, default `"warning"` | An obsolete HTML attribute (`align` on a `<p>`, `bgcolor` on a `<table>`) reported as a problem on the attribute's name, in HTML files and in a Markdown file's HTML blocks, after the JetBrains IDEs' "Obsolete attribute" inspection, which is a warning there too (the owner's request, 2026-12-21, from RustRover's Problems tool on WEEP's own README). WEEP's own inspection, since the HTML server reports none: what is obsolete is the HTML Standard's list ("Non-conforming features", bundled as `crates/weep-syntax/data/html/obsolete-attributes.txt` by `tools/html/make_obsolete_attributes.py`, CC BY 4.0), without the entries the standard gives with an exception (`border` on `img`, `name` on `a`). The Problems tool names its source "HTML". Not read: HTML inline in a Markdown paragraph, and the templates of Vue, Svelte, Astro and Razor. Behaviour only: the words are WEEP's (`workspace/markup_inspect.rs`) |
| `weep.harper` | settings prefix, default `{"harper-ls": {"linters": {"SpellCheck": false}}}` | Harper's server (`harper-ls`, the Markdown pack's optional row): it asks for its settings with no section and reads them under `harper-ls`, so a rule is `weep.harper.harper-ls.linters.<Rule>` (e.g. `LongSentences: false`). Its spell check is off: WEEP's spellchecker owns misspelt words |
| `weep.when` in a keymap entry | key, a gpui key context predicate | The condition a binding is heard under, in place of the contexts WEEP's action table gives its action (`keymap::contexts_of`): `{"key": "ctrl-k", "action": "copy", "weep.when": "Editor && !Popup"}`. gpui's predicates: an identifier names a context of the focused element or one of its ancestors' (`Editor`, `Workspace`, `FileTree`, `Terminal`, `Popup`, `SearchTool`, `DataGrid`, `MarkdownPreview`, ...; the When column shows each action's), with `!`, `&&`, `\|\|`, parentheses and `>` (a context inside another: `Workspace > FileTree`); `&&` asks both of one element's context. Under it the action's first gpui action binds once in that condition alone (its components' other keys too, `confirm`'s Space in a list, are not bound then). A removal entry (`"-copy"`) takes the chord only from the bindings with the same `weep.when`: one with none (all of Fleet's) from those with none, so a conditioned binding of the user's survives a removal of the preset's on the same chord. Fleet's keymap entries have no condition (its keymap classes read `key`, the platform keys, `action` and `trigger`), hence WEEP's own key; VS Code's `when` and its context names (`editorTextFocus`) are not read. An expression gpui does not parse binds nothing and is said on standard error; the Keymap tab refuses to write one |
| `workspaceName` in `layout.json` | key | The name "Rename Workspace..." (`rename-workspace`, Fleet's id) gave the workspace, shown in the toolbar and the workspace menu's recent rows; absent for the folder's name. Fleet keeps it in its own recent-workspaces store, whose format is not WEEP's |
| `weep/show-smart-mode` | action | What a click on the toolbar's lightning does, by keys: Smart Mode on when it was off, and its card opened with the focus, Tab walking its button and its "Try again" links. Fleet's lightning has no action id |
| `weep/show-workspace-menu` | action | The workspace menu under the toolbar's workspace name, by keys (its rows are Fleet's ids). Fleet's name button has no action id |
| `weep/show-settings-menu` | action | The menu under the toolbar's gear, by keys: Fleet's rows Settings (`open-settings`), Keymap (`select-keymap`), Theme (`select-theme`) and Configure Workspace... (`weep/configure-workspace`); Plugins (`open-plugins`, the Plugins tab with the installed packs, `docs/plugins.md` step 4); Fleet's What's New and License Manager rows have nothing behind them in WEEP and are left out. Fleet's gear has no action id |
| `weep/configure-workspace` | action | The gear menu's "Configure Workspace...": the Settings tab, an open one reused, switched to the workspace scope. Fleet's row has no action id |
| `weep/maximize-editor` | action | Ctrl+Shift+F12 (⇧⌘F12 on macOS) hides the open panels. Press it again to restore them. Fleet's `hide-all-panels` has no restore step. |
| `weep/next-tool-tab` | action | The next tool tab, around the ends, in the panel holding the focus. Fleet's `next-tab` and `prev-tab` are the editor's tabs; the keyboard probe found no chord that walks a panel's tab row |
| `weep/prev-tool-tab` | action | The tool tab before, likewise |
| `weep/close-tool-tab` | action | Closes the active tool tab of the panel holding the focus. Fleet's `close-tab` closes an editor tab (WEEP's closes a focused terminal's too) |
| `weep/install-desktop-entry` | action | Linux only ("Install Desktop Entry"): writes `applications/weep.desktop` (Exec= the running binary) and the logo into hicolor (16, 22 and 24 px the small SVG, `scalable` the full one, the 256 px PNG) under `$XDG_DATA_HOME`, the files `tools/linux/install-desktop.sh` writes, then refreshes KDE's sycoca; a notification says what and where (`desktop_entry.rs`). On Wayland the window's icon comes from the entry named after the app id `weep`. Fleet has no action for it. At start, when no data folder holds `weep.desktop`, a notification offers it once on the machine (a marker in WEEP's config folder), never under `WEEP_CONFIG_DIR` (the probes) |
| `weep/uninstall-desktop-entry` | action | Linux only ("Uninstall Desktop Entry"): removes exactly those six files, no folder, as `install-desktop.sh --uninstall` does |
| `weep/move-tab-into-new-window` | action, no chord | "Move into New Window": every file tab of the active split opens in a window of its own on the same workspace, in their order with the active one active, each caret and unsaved text with them, and they leave this window (the split's Settings or tool tabs stay; a window whose last tab left closes), as a tab dragged out of the window does; its corner at the pointer. A row of the editor tab row's menu (a right click past the last tab, WEEP's own at the owner's ask, VS Code's rows, which act on the whole editor group). Fleet has a tab torn off by the mouse only, with no action id |
| `weep/copy-tab-into-new-window` | action, no chord | "Copy into New Window": the same, the tabs staying here too; the new window reads the files from disk and follows this window's saves (unsaved text stays here) |

**View › Side Panels** and the editor tab bar's **⋮** menu show **Maximize Editor** or
**Restore Panels**. Restore keeps any panel you opened in the meantime. If you reopen a panel
and close it yourself, it stays closed. **Hide All Panels** cancels the restore.
WEEP saves the layout as if you had restored the panels.

The other main menu rows (`crates/weep/src/main_menu.rs`) use Fleet's ids,
read off Fleet's menu by chord or by a chord added in its Keymap tab (the menu
lanes' probe, 2026-12-18). Two came from Fleet's keymaps instead: `maximize-window` (Window ›
Maximize; Fleet's `intellij.json` binds it on macOS) and `new-workspace` (New Window;
`vscode.json`). `about`, WEEP's id for About before Fleet's `show-about-dialog` was seen, is
kept as its alias, so a keymap naming it binds.

## Vim mode

Fleet's `vimEmulationEnabled` turns the mode on (its Settings row, "Enable Vim emulation",
General). Fleet's plugin reaches only the editor; these take it further, and are read only
while `vimEmulationEnabled` is on (`crates/weep-settings/src/vim.rs`). Fleet has no action ids
for vim; the keys go to the engine (`weep-vim`) before the keymap, and WEEP's own actions are
only for the vimrc (`crates/weep/src/vim_rc.rs`).

| Id | Kind | Does |
|---|---|---|
| `weep.vim.lists` | setting, bool, default `true` | j and k, gg and G, Ctrl+D and Ctrl+U (half a page) and `/` (the type-to-search, where a list has one) in every list (`list.rs`) and the Files tree, where Fleet's j and k open the tree's speed search; Ctrl+W then h/j/k/l/w in a panel moves to the editor or the panel on that side. Fleet's plugin leaves lists alone |
| `weep.vim.fields` | setting, bool, default `true` | Escape in a single-line field (the find bar, Goto, the prompts) goes to vim's normal mode, a second Escape does what one did before; normal mode takes h l w b e 0 $ x, i a A I, dw cw dd cc D C and u (`crate::vim::FieldVim`). Fleet's plugin has no fields |
| `weep.vim.ctrlKeys` | setting, string, default absent | The Ctrl chords vim mode takes from the keymap, as their keys (`"dufbeyorawx["`); absent, the ones Fleet's plugin takes (Ctrl+D U F B E Y O R A X W and Ctrl+[, `weep_vim::FLEET_CTRL_CHORDS`). Adding `v` gives Ctrl+V to visual block mode instead of Fleet's paste. Fleet's plugin has no such choice |
| `weep.vim.rcFile` | setting, string, default absent | The vimrc vim mode sources: a path, `~` the home folder, a relative one in WEEP's config folder. Absent (or empty), `vimrc` in WEEP's config folder, else `~/.ideavimrc` (Fleet's plugin is IdeaVim's engine); never `~/.vimrc`. Sourced at the start and whenever vim mode turns on, and again, the old mappings cleared, when the file changes (the settings' once-a-second poll); its errors in one notification a load, the first lines and "and N more", with Edit Vim RC File as the link. Fleet's plugin reads no file it says |
| `weep.vim.persistState` | setting, bool, default `true` | Keeps the engine's registers, file marks, command and search histories and last search and substitute between runs (Vim's viminfo) in `vim-state` in WEEP's config folder, one file for every window: read after the vimrc the first time vim mode is on, written whole (a temporary file renamed) at the quit and every minute while it changed; only a run that read it writes it. Fleet's plugin keeps nothing |
| `weep/vim/edit-rc` | action, no chord | "Edit Vim RC File": the vimrc `weep.vim.rcFile` names or the one found, in a tab; with none, an empty `vimrc` made in WEEP's config folder. A save sources it again |
| `weep/vim/reload-rc` | action, no chord | "Reload Vim RC File": sources the vimrc again now, its mappings cleared first; a notification says what came of it |

While vim mode is on, the Keymap tab's table (`weep.keymap.style` "table") lists what vim hears
before the keymap (`crates/weep/src/keymap_view/vim_rows.rs`): a row per vimrc mapping (Source
"Vim RC"; its keys a box each as the table writes keys, "Space", "f", "Ctrl+L"; the title of the
action an `<Action>(id)` runs with the id muted, else "Vim | " and its right side, `<Nop>` as
"Vim | Disabled", with the left side in Vim's notation as the id; When its modes, "vim normal,
visual"), a row per Ctrl chord vim takes in the editor (Source "Vim", "Vim | Half Page Down", id
`<C-d>`; its modes after `Editor` when not all of normal, visual and insert; a chord vim has no
meaning for has none, a chord a mapping of it alone has is that mapping's row), and the keys
`weep.vim.lists` and `weep.vim.fields` give (j, k, gg, G, Ctrl+D, Ctrl+U, a panel's Ctrl+W and
`/` in `List, FileTree`; Escape in `Input`). They come first, and first in Sort by Precedence;
`@source:vim` finds them all, `@source:vimrc` the mappings, a quoted `"<Space>ff"` a mapping by
its keys (the `<...>` names in any case). A keymap binding heard while an editor has the focus
(its `weep.when` or contexts evaluated as gpui does against the stack `Workspace`, `Editor`, so
the workspace's Ctrl+F, Ctrl+R, Ctrl+O too) is marked by what the engine takes
(`weep_vim::Vim::ctrl_chord_modes`, with the mappings' modes): a chord taken in normal, visual
and insert mode muted with "· Vim takes it" after its When (the When kept whole, the note giving
way to an ellipsis), one taken in some "· Vim in normal, visual mode" (Ctrl+X still cuts while
typing), a key vim's normal mode uses (a char, Shift with one, Space, Escape, Enter, Backspace,
Tab, Delete, Insert, the arrows, Home, End, Page Up and Down) "· Vim first"; F-keys, Alt, Ctrl+Shift, the platform's key and chords vim leaves are not
marked. A vim row's menu has Edit Vim RC File, Show Same Shortcuts and Copy Action ID (a mapping
that runs an action), no edit; Enter on a mapping opens the vimrc. The shortcut dialog names a
chord vim takes "(taken by vim in the editor)", with the modes when not all, among its
conflicts. The rows follow vim mode, `weep.vim.ctrlKeys`, the two settings and the vimrc live.

## Helix mode

WEEP's own (`docs/helix.md`): Fleet 1.48 has no Helix mode, and no action id, settings key or
`documentation.yaml` of it names one (`tools/fleet-probe/inventory.py` on Fleet 1.48.261,
2026-12-24). The keys go to the engine (`weep-helix`) before the keymap, as vim mode's do; one
modal mode acts at a time, Helix mode when both are switched on
(`weep_settings::helix::modal`), which a notification says once a run.

| Id | Kind | Does |
|---|---|---|
| `weep.helix.enabled` | setting, bool, default `false` | Helix's modal, selection-first editing in the editors (Settings, General, "Helix mode", beside vim's rows). With `vimEmulationEnabled` on too, Helix mode is the one in use and vim mode's own keys (`weep.vim.*`) rest |
| `weep.helix.keyHints` | setting, bool, default `true` | The popup of the keys that may follow a pending one (`g`, `m`, `z`, Space, Ctrl+W, `[`, `]`, `"`, `mi`), over the status bar's right end in both skins; Helix's `auto-info`, which `:set auto-info false` and a config's `[editor]` also turn off |
| `weep.helix.configFile` | setting, string, default absent | The Helix `config.toml` Helix mode reads: a path, `~` the home folder, a relative one in WEEP's config folder. Absent (or empty), `helix.toml` in WEEP's config folder, else Helix's own `config.toml` (`$XDG_CONFIG_HOME/helix`, `~/.config/helix`, `%AppData%\helix`) for its `[keys]` tables alone. Read at the start and whenever Helix mode turns on or the file changes, never written: the `[keys.normal]`, `[keys.select]` and `[keys.insert]` tables over the default keymaps and the `[editor]` options the engine has (`docs/helix.md` lists them); a command or option WEEP lacks is passed over and said in one notification a load. Read only while Helix mode is on |
| `weep.helix.ctrlKeys` | setting, string, default absent | The Ctrl chords Helix mode takes from the keymap, as their keys; absent, `"dufboiaxwr"` (Ctrl+D U F B O I A X W R: `weep_settings::helix::HELIX_CTRL_CHORDS`). Ctrl+C (Helix's comment toggle) and Ctrl+S (its jumplist save) stay WEEP's copy and save unless added. A chord is taken only where the engine binds it (Ctrl+A in insert mode stays Select All). Alt chords need no key: one goes to the engine where its keymap binds it, else to WEEP's keymap |
| `weep.helix.lists` | setting, bool, default `true` | Helix's moves in every list, by the code of `weep.vim.lists`: `j` `k`, `gg` `ge`, Ctrl+D and Ctrl+U, `/`, and Ctrl+W between the panels and the editor. Only while Helix mode is the one in use |
| `weep.helix.persistState` | setting, bool, default `true` | Registers (with their value per selection) and the prompts' histories kept between runs in `helix-state` in WEEP's config folder, as `weep.vim.persistState` keeps vim's: read the first time Helix mode is on, written at the quit and once a minute while it changed, by a run that read it |
| `weep/smart/restart-servers` | action, no chord | "Restart Language Servers": every language server of the workspace stopped and started again for the open documents. Helix's `:lsp-restart` runs it; Fleet has no id for it. Nothing with Smart Mode off |
| `weep/helix/edit-config` | action, no chord | "Edit Helix Config File": the file `weep.helix.configFile` names, else WEEP's own `helix.toml`, in a tab, made with a commented template when missing (never Helix's own file). A save reads it again. `:config-open` runs it |
| `weep/helix/reload-config` | action, no chord | "Reload Helix Config File": reads the config again now over the default keymaps and options; a notification says what came of it. `:config-reload` runs it |

Helix's own names are no ids of WEEP's: a config binds keys to Helix's command names
(`move_char_left`, `:write`), which the engine reads; Space mode and the other keys that need
the IDE run WEEP's actions by their Fleet ids (`docs/helix.md`, "Space mode").

## Rust (M9), and what M10 added

| Id | Kind | Does |
|---|---|---|
| `weep/tests/jump-to-tool` | action | Shows the Tests tool. Fleet has no tests tool. M12: answers (Goto's Actions, the keymap) only where the workspace holds a file of a language with a test runner |
| `weep/tests/rerun-failed` | action | Runs the last run's failed tests again. Fleet's `run/rerun*` ids rerun a whole configuration. M12: gated as the one above |
| `weep/call-hierarchy` | action | The callers and callees of the function at the caret, in the Hierarchy tool. Fleet has none |
| `weep/call-hierarchy/jump-to-tool` | action | Shows the Hierarchy tool (M12: it holds the type hierarchy too; the id is M9's) |
| `weep/type-hierarchy` | action | M12: the subtypes and supertypes of the type at the caret, in the Hierarchy tool, from any server with a type hierarchy. Fleet has none |
| `weep/expand-macro` | action | The expansion of the macro call at the caret, in a popup. Fleet has none |
| `weep/linter/run` | action | Runs the linter (rust-analyzer's check) now |
| `weep/linter/cancel` | action | Stops the check that is running |
| `weep/linter/use-check` | action | Sets Fleet's `rust-analyzer.check.command` to `check` |
| `weep/linter/use-clippy` | action | Sets Fleet's `rust-analyzer.check.command` to `clippy` |
| `weep/debug/memory/jump-to-tool` | action | Shows the Memory tool. Fleet's debugger has no memory view |
| `weep/debug/disassembly/jump-to-tool` | action | Shows the Disassembly tool |
| `weep/debug/parallel-stacks/jump-to-tool` | action | Shows the Parallel Stacks tool |
| `weep/debug/add-data-breakpoint` | action | A data breakpoint on the variable selected in the Debug tool |
| `weep/debug/show-in-memory` | action | The Memory tool at the selected variable's address |
| `weep/build/jump-to-tool` | action | Shows the build tool's tool (M9's Cargo tool). Fleet has none. Titled in Goto by the build tools present ("Jump to Cargo Tool", "Jump to npm Tool"). `weep/cargo/jump-to-tool` until 2026-12-09, now its alias |
| `weep/build/refresh` | action | Reads the workspace's packages again (`cargo metadata`, a `package.json`), titled as the one above ("Refresh npm Projects"). `weep/cargo/refresh` until 2026-12-09, now its alias |
| `weep/cargo/jump-to-tool`, `weep/cargo/refresh` | actions, aliases (2026-12-09) | The old ids of the two above: a keymap naming them binds the same action, its chord shown beside the new id; Goto, menus and WEEP's own keymaps name only the new ids |
| `weep/coverage/jump-to-tool` | action | Shows the Coverage tool. Fleet has no coverage |
| `weep/coverage/run` | action | Runs the tests under coverage |
| `weep/coverage/clear` | action | Forgets the last coverage run, the gutter's stripes with it |
| `weep/run/apply-fix` | action | Applies the compiler's suggested fix for the message selected in a run tool's output |
| `weep.cargo.registryLookups` | setting, bool, default `false` | Lets WEEP ask crates.io for crate names and versions (decision 4). Read from the user's own settings. Its Settings row shows only where cargo's build tool is present (the web pack's review, A13) |
| `weep.editor.showInlineProblems` | setting, bool, default `true` | A problem's message at its line's end and the labels on its related spans; a proofreader's remarks (Harper's grammar, typos and style) are never put there |
| `weep.editor.showGutterMarks` | setting, bool, default `true` | The gutter's marks on implemented, implementing and recursive items |
| `weep.coverage.showInGutter` | setting, bool, default `true` | The last coverage run's stripes in the gutter |
| `weep.tests.runner` | setting, a string, default `"cargo"` | What runs a test configuration for the Tests tool. M12: each test runner names the values it takes and passes over the others'; libtest's are `"cargo"` and `"nextest"` |
| `weep.debugger.skipStdlibInStepping` | setting, bool, default `false` | A step into std, core or alloc carries on out of it. Fleet has no step filter |
| `weep.debugger.skipDependenciesInStepping` | setting, bool, default `false` | The same for the crates `Cargo.lock` takes from a registry or git. The web pack: also `**/node_modules/**` in js-debug's `skipFiles` |
| `weep/insert-live-template` | action, no chord (M10) | A list of the file's snippets in the Goto frame, filtered as you type; Enter inserts one at every caret with a session. The IDEs' Insert Live Template; Fleet has no snippet list (its `insert-snippet` expands the prefix at the caret) |
| `weep/goto/git` | action, no chord (M12) | Goto's titled list "Branches and Commits": the local and remote branches, then the newest commits of HEAD (5000 read), a branch by name, a commit by a hash prefix; Enter shows the branch's log or the commit in the History tool (never a checkout). Only in a git repository. Fleet's Goto has no Git rows; the IDEs' Search Everywhere does |
| `snippets/` in WEEP's config folder | file location (M10) | The user's snippets in Fleet's `snippets.json` format: `<language>.json`, and `*.code-snippets` files with a `scope`. Fleet has no user snippet file at all (the forms probe, `docs/fleet-probe.md` "Snippets") |

Fleet's own ids M9 uses: the action `run/test/show-comparison-failure` (the assert diff), the
settings `rust-analyzer.check.command` and `rust-analyzer.cargo.features`. `select-toolchain`
and the `toolchains` key are Fleet's too; M10 built them for Rust (`weep-toolchain`,
`docs/fleet-probe.md`, "M10: toolchains"), with no chord, as in Fleet's keymaps.

M9's `weep/go-to-implementations` is gone (M12): Fleet has the id, `go-to-sub`
(`actions.txt`; Cmd+Alt+B, Alt+Shift+B in its keymap), and `go-to-super` for the other
direction (in six of its preset keymaps, with no chord in its own), and WEEP now binds both.

M12 made the build tool's tool, Coverage, manifest help and the checker's status item common
and added no id. The ids that named cargo for something common were renamed on 2026-12-09 (the
owner's decision: neutral ids, the old ones kept as aliases): `weep/cargo/jump-to-tool` and
`weep/cargo/refresh` are `weep/build/jump-to-tool` and `weep/build/refresh` (the old ids an
alias in `keymap.rs`'s action table, as Fleet's own synonyms are), and `layout.json`'s
`cargoFeatures` is `buildChoices` (the build tool's choices; an entry with the old name is read
and written back under the new). Kept, as Cargo's own: `weep.cargo.registryLookups`, which lets
WEEP ask crates.io and nothing else, beside npm's `weep.npm.registryLookups` (each manifest help
names its own key, `weep_crates::Help::lookups_key`, so a neutral key would have to mean every
registry at once and the user would lose the choice per registry); `weep.tests.runner`'s value
`"cargo"` (libtest's own); the icon `weep/cargo` (Cargo's). Still naming a Rust command for
something common, and not containing `cargo`: `weep/linter/use-check` and
`weep/linter/use-clippy` (the commands of rust-analyzer's check; a checker lists the actions
that choose its commands). `weep/build/*` and `weep/coverage/*` answer, in Goto and from the
keymap, only where a language present has a build tool (for coverage, one that measures it),
`weep/linter/*` only where one has a checker; an alias answers where its new id does.

The seven tool names (Tests, Hierarchy, which was Call Hierarchy until M12, Cargo, Coverage, Memory, Disassembly, Parallel
Stacks) are WEEP's own as well; a tool has no id beyond its jump-to-tool action.

## The language seam (M11) and the web languages' servers

Fleet has `nodejs.eslint` and `nodejs.typescript` (the paths of the two packages) and no key
for a server's own settings, so each server's settings live under a prefix of WEEP's own, the
one its row in the language table names (`crates/weep-lang/src/table.rs`). The keys below a
prefix are the server's, passed through as they are.

| Id | Kind | Does |
|---|---|---|
| `weep.vtsls.*` | settings, a prefix | The TypeScript server's own section (`vtsls`), when the server is vtsls: `weep.vtsls.autoUseWorkspaceTsdk` reaches it as `vtsls.autoUseWorkspaceTsdk`. Since step 7's review `weep.vtsls.tsserver.globalPlugins` and `weep.vtsls.typescript.globalTsdk` are read from the user's own settings only (`USER_ONLY`): a workspace's `.fleet/settings.json` cannot choose the modules tsserver loads. The plugins WEEP gives vtsls for a framework go after the user's own `globalPlugins`; a plugin the user lists by name keeps the user's entry |
| `weep.typescript.*` | settings, a prefix | The `typescript` section a TypeScript server asks for (VS Code's keys: `weep.typescript.inlayHints.parameterNames.enabled`). Since step 7's review `weep.typescript.tsdk`, `weep.typescript.npm`, `weep.typescript.tsserver.nodePath` and `weep.typescript.tsserver.pluginPaths` are read from the user's own settings only (`USER_ONLY`): each chooses a module or a program tsserver loads or runs |
| `weep.typescript.disableAutomaticTypeAcquisition` | setting, bool, default `true` | Under that prefix, and the one key WEEP sets itself: a TypeScript server left alone fetches `@types` packages through npm for what a file imports. WEEP downloads nothing unasked, so it is off; `false` lets the server do it (VS Code's key and default are the other way round). Since the web pack's review (A10) read from the user's own settings only: a workspace's `.fleet/settings.json` cannot turn type acquisition on (`weep_lsp::servers::USER_ONLY`) |
| `weep.javascript.*` | settings, a prefix | The same server's `javascript` section |
| `weep.eslint.*` | settings, a prefix | ESLint's server's settings over WEEP's defaults for them (the VS Code extension's keys without their `eslint.`: `weep.eslint.run`, `weep.eslint.nodePath`, `weep.eslint.workingDirectory`) |
| `servers/` in WEEP's config folder | file location | Where a language server is installed on the user's click (rule 4 of admission), a folder per server: `servers/eslint/node_modules/...`. Read for a server before `PATH`, after the project's own `node_modules/.bin`; nothing there is updated by WEEP. The web pack: rows that install the same packages share the first such row's folder (`Server::install_folder`), so ESLint, HTML, CSS and JSON all live in `servers/eslint/` (`vscode-langservers-extracted`) |

## Packs (`docs/plugins.md`)

Fleet's plugins are its own and have no keys a user sets for them, so these are WEEP's. A
change takes effect at once, while WEEP runs (`docs/plugins.md`, "What is live"): the settings
file edited by hand as well as the Plugins tab (Fleet's `open-plugins`), which writes
`weep.packs.enabled` and `weep.packs.disabled` into the user's own settings file and says so.

| Id | Kind | Does |
|---|---|---|
| `weep.packs.enabled` | setting, a list of pack ids, default `[]` | The user's packs that are loaded, each a folder `packs/<id>/` in WEEP's config folder, in the order they claim rows (the first has a taken id). Read from the user's own settings only: a workspace's `.weep/settings.json` or `.fleet/settings.json` cannot enable a pack |
| `weep.packs.disabled` | setting, a list of pack ids, default `[]` | The bundled packs left out of the language table (`c-cpp`, `jig`). Every bundled pack is enabled unless listed. A user's pack with a bundled pack's id loads only once that one is listed here. Read from the user's own settings only |
| `weep.packs.recommended` | workspace setting, a list of pack ids | The packs a workspace suggests, in its own `.weep/settings.json`. Reported (`weep_pack::recommended`: those not enabled), never enabled by it: a notification with a link to the Plugins tab, once a workspace and list (remembered in `packs-recommended-said` in WEEP's config folder). The Plugins tab's Mark as Required for Workspace (Fleet's, in the row's "..." and the detail) appends a pack's id to it, Unmark as Required for Workspace takes it out (the key with the last id), written through `weep-folder`'s rules |
| `packs/` in WEEP's config folder | file location | The user's packs, a folder per pack named by its id. Nothing is read as a pack from a workspace's `.weep/` or `.fleet/` |
| `packs-granted.json` in WEEP's config folder | file location | What each user pack asked for when it was turned on (its manifest's `capabilities`, by id). A pack whose new version asks for more is turned off and said, until turned on again; a removed pack's record goes |
| `pack-tools/<id>/` in WEEP's config folder | file location | The programs a pack's `[install]` installs on the user's click (`npm install --prefix` this folder), looked for first by the pack's processes; kept across the pack's updates |
| `weep/install-pack` | action | The Plugins tab's "Install from Disk...": a path prompt as `open`'s for a pack's folder or `.zip`, checked as `--check-pack` does before it is copied into `packs/<id>/`. A new pack is left off; one installed over a pack of its id updates it in place, keeping it on or off unless the new version asks for more, which leaves it off. Fleet installs from its marketplace and has no id for this |
| `--check-pack <folder>` | command line | Checks a pack's folder as WEEP would load it (manifest, rows, ids against the bundled table; for a pack with code its world against the host's, its `pack.wasm` compiled and its exports compared with the manifest's `parts`, its actions and test runners listed), prints what is wrong, exits 1; no window |
| `<id>:<action>` | action, a pack's | An action of the enabled pack `<id>` with code (`docs/plugins.md`, step 3): in Goto's Actions list under the name the pack gives it when its check passes as the list opens, bindable in `keymap.json` like any action (`{"key": "ctrl-alt-w", "action": "sample:word-count"}`). No Fleet id has a `:`, so none is taken. A chord to an action the pack does not have, or of a pack not enabled, is left unbound or says so when pressed. The `:` form is not under `weep/`: the pack's id is its namespace |
| `<id>.<key>` | setting, a pack's | A key of the enabled pack `<id>`'s settings page (`docs/plugins.md`, step 5: `weep:pack@0.2.0`'s `settings-page`, a JSON schema's subset), shown as a section titled with the pack's name in the Settings tab's both scopes, its type and default the page's. Read by the pack alone, through `settings.get`, the workspace's `.weep/settings.json` over the user's: a workspace may set a pack's keys, which is safe because no capability, and nothing that enables a pack, is read from them, and a pack reads no key but its own page's. No Fleet key and no `weep.` key starts with a pack's id (checked when the pack loads). The sample pack's are `sample.minLength`, `sample.ignoreCase` and `sample.sort` |
| `cache/packs/` (`weep/packs` in WEEP's cache folder) | file location | Packs' compiled components (`Component::serialize`, named by the SHA-256 of wasmtime's compatibility hash and the component, at most 64), so a second start does not compile again. `$XDG_CACHE_HOME/weep/packs` or `~/.cache/weep/packs`, `~/Library/Caches/weep/packs` on macOS, `%LOCALAPPDATA%\weep\packs` on Windows |
| `weep.packs.index.enable` | setting, bool, default `false` | Whether WEEP reads the pack index (`docs/plugins.md`, step 6): with it on, the Plugins tab's "Available" section lists the index's packs and offers Install; off, the section says so with a link to the setting, and nothing is fetched or read from the cache. Read from the user's own settings only (`USER_ONLY`): a workspace's `.weep/settings.json` or `.fleet/settings.json` cannot turn it on (`weep_pack_index::Gate::from_user`). Settings › Application › Pack Index. Unlike the packs' lists it takes effect at once |
| `weep.packs.index.url` | setting, string, default `""` | Another address for the index (a mirror, a test's server); empty is `https://weep.cc/packs/index.json`. HTTPS, or plain HTTP to `127.0.0.1`, `localhost` or `[::1]` alone; archives the index names are held to the same rule. Read from the user's own settings only |
| `cache/pack-index/` (`weep/pack-index` in WEEP's cache folder) | file location | The index as last fetched (`index.json`: its address, when, the text as served), used without asking for an hour, and when asking fails (the section says how old it is). A copy of another address is never used. Gear › Refresh Index asks again |

## The web pack (`docs/web.md`)

Fleet has the run.json types and their fields (`npm`, `node`, `nodeAttach`, `browser`,
`vitest`, `jest`, `mocha`, in its `documentation.yaml`), the "On reformat" keys
(`editor.formatOnSave`, `prettier.mode`, `prettier.applicableFilesGlob`,
`prettier.specificBinary`, `nodejs.editor.formatOnSave.eslint.mode` and `.glob`,
`nodejs.editor.formatOnSave.stylelint.mode` and `.glob`), `nodejs.interpreters` and
`toolchains`, so those are Fleet's and WEEP reads them verbatim; the values of the three
`mode` keys (`"Auto"`, `"Disabled"`, `"Enabled"`) are an estimate (`docs/fleet-probe.md`, "The
web pack"). Fleet has no key for the HTML, CSS or JSON servers' settings, schemas, the npm
registry, a debug server or the test reporters: those below are WEEP's own. No action id was
added: Fleet's `reformat-code`, `comment-line`, `comment-block`, `go-to-declaration`,
`run/test/show-comparison-failure` and `debug/*` carry the pack, and `weep/build/*` (then `weep/cargo/*`),
`weep/tests/*` and `weep/coverage/*` (M9) now answer where a web language or a `package.json`
is present.

| Id | Kind | Does |
|---|---|---|
| `weep.html.*` | settings, a prefix | The HTML server's `html` section (VS Code's keys: `weep.html.format.wrapLineLength`). The HTML server also asks for `css` and `javascript`, answered from `weep.css.*` and M11's `weep.javascript.*` |
| `weep.css.*`, `weep.scss.*`, `weep.less.*` | settings, prefixes | The CSS server's three sections, one a dialect (`weep.css.lint.unknownProperties`) |
| `weep.json.*` | settings, a prefix | The JSON server's `json` section over WEEP's defaults (`validate.enable` and `format.enable` true, `schemaDownload.enable` false, the three schema associations below), pushed to the server at its start and at every change |
| `weep.json.schemas` | setting, a list of `{"fileMatch": [...], "url": ...}` | VS Code's `json.schemas`. Replaces WEEP's default associations (`package.json`, `tsconfig.json` and `tsconfig.*.json`, `jsconfig.json` and `jsconfig.*.json` with SchemaStore's addresses, answered with the empty schema while downloads are off). An entry with an `http:` or `https:` address is taken from the user's own settings only; a workspace's other entries are kept beside them (`weep_lsp::servers::USER_ONLY`) |
| `weep.json.schemaDownload.enable` | setting, bool, default `false` | Whether WEEP fetches a schema's `http:` or `https:` address the JSON server asks for (one GET, kept in `schemas/`). VS Code's key name under WEEP's prefix. Read from the user's own settings only: a workspace cannot turn it on |
| `weep.npm.registryLookups` | setting, bool, default `false` | Lets WEEP ask the public npm registry for package documents and name searches in `package.json` (the owner's decision 6, as `weep.cargo.registryLookups`). Read from the user's own settings. Its Settings row ("Look up packages on the npm registry", beside cargo's) shows only where npm's build tool is present |
| `weep.web-check` | run.json type | The project's own checker over the package in `workingDir` (`docs/web/checkers.md`): `tsc`, `vue-tsc`, `svelte-check` or `astro-check` from its `node_modules`, under the workspace's Node.js. What the npm tool's "Check" starts. Fleet has none |
| `checker`, `tsconfig` | fields of `weep.web-check` rows | The checker by one of those four names (absent: the one the project has), and the one configuration to check with (absent: the folder's and every one its `references` lead to). Not settings |
| `web-check/` in WEEP's cache folder | file location | `tsc`'s and `vue-tsc`'s incremental state, a file a configuration, so that none is written into the project |
| `weep.port`, `weep.host` | run.json fields of `nodeAttach` and `browser` rows | Attach to an inspector port (`node --inspect`), or to a browser started with `--remote-debugging-port`, instead of a process id or a launch; host `127.0.0.1` unless said. Fleet's `nodeAttach` has `pid` and `kind` alone |
| `weep.webRoot` | run.json field of `browser` rows | The folder the page's files are served from, for source maps; the row's folder unless said |
| `browserKind: "edge"` | a value of Fleet's field | Edge through js-debug's `pwa-msedge`. Fleet's documentation says only `chrome` is supported |
| `packageManagerKind: "bun"` | a value of Fleet's field | Bun as an `npm` row's package manager. Fleet documents `npm`, `yarn` and `pnpm` |
| `adapters/` in WEEP's config folder | file location | Debug adapters installed on the user's click: `adapters/js-debug/1.117.0/` (the pinned release, unpacked whole). Never updated |
| `schemas/` in WEEP's config folder | file location | JSON schemas fetched with `weep.json.schemaDownload.enable`, a file per address (`<address made a name>-<hash>.json`); they answer later requests also with the key off again |
| `browser-profiles/<kind>` in WEEP's config folder | file location | The browser profile a debugged page runs in (`chrome`, `edge`), kept between sessions; never the user's own profile |
| `servers/missing-said` in WEEP's config folder | file | The package folders whose missing optional server (HTML, CSS, JSON) was said once on this machine |
| `test-reporters/` in WEEP's cache folder | file location | The four test reporters (`weep-vitest-reporter.mjs`, `weep-jest-reporter.cjs`, `weep-mocha-reporter.cjs`, `weep-node-reporter.mjs`), written from the binary at a runner's first run; the runners' own report files of a fallback run, removed after it |
| `npm-registry/` in WEEP's cache folder | file location | Earlier registry answers, `npm-registry/packages/<name>.json`, keeping only tags, versions and deprecations (crates.io's is M9's `crates-io/`) |
| `##weep-test:` | a line's mark on a test run's standard output | Then a JSON object: a record of WEEP's test protocol (`crates/weep-run/src/testing/web/protocol.rs`). A line without it is the console's |
| `weep-manifest-help` | a problems source | The manifest help's findings in `package.json` and `Cargo.toml`, kept apart from a server's problems on the same file (the Problems tool names who reports a problem) |
| `WEEP_DAP_TCP` | environment variable | Makes a server adapter (js-debug) listen on a TCP port on 127.0.0.1 instead of a Unix socket (a named pipe on Windows), which any local user can reach: a way out, not a setting |
| `WEEP_TEST_NODE_MODULES` | environment variable, for tests | A `node_modules` holding `vitest`, `jest`, `mocha`, `@vitest/coverage-v8` and `c8`, linked into the fixtures of `weep-run`'s, `weep-npm`'s and `weep-dap`'s tests against the real runners; without it (or the next) they skip with a message |
| `WEEP_TEST_NPM_INSTALL` | environment variable, for tests | `1`: those tests `npm install` the runners into a temporary folder themselves. The only way a test fetches the runners (the review's A16), so `cargo test --workspace` and CI download nothing |
| `WEEP_NPM_ONLINE` | environment variable, for tests | Set: `weep-npm`'s tests against the real registry and each package manager's real lock file run |

### Step 7: the frameworks (`docs/web/frameworks.md`)

Fleet has `tailwindcss.languageServerPath` (its bundled Tailwind server's path), read verbatim
(from the user's own settings only, decision 6; the Tailwind lane's). Fleet has no key for Vue's,
Svelte's or Astro's servers, nor for Tailwind's settings: those below are WEEP's own. No action
id was added.

| Id | Kind | Does |
|---|---|---|
| `weep.vue.*` | settings, a prefix | Vue's server's `vue` section. The server also asks for `html`, `css`, `typescript`, `javascript` and `emmet`, answered from `weep.html.*`, `weep.css.*`, `weep.typescript.*` (type acquisition off), `weep.javascript.*` and `weep.emmet.*` |
| `weep.emmet.*` | settings, a prefix | The `emmet` section Vue's server asks for |
| `weep.svelte.*` | settings, a prefix | Svelte's server's `svelte` section (VS Code's keys: `weep.svelte.plugin.svelte.compilerWarnings`). The server never asks: its own section and `typescript`, `javascript`, `css`, `scss`, `less`, `html`, `emmet` and `prettier` (from `weep.typescript.*`, type acquisition off, `weep.javascript.*`, `weep.css.*`, `weep.scss.*`, `weep.less.*`, `weep.html.*`, `weep.emmet.*`, `weep.prettier.*`) are sent at its start as `initializationOptions.configuration` and pushed whole at every change. The server lays what it is sent over what it had, so a key removed takes effect at its next start (but `compilerWarnings`, taken whole) |
| `weep.prettier.*` | settings, a prefix | The `prettier` section Svelte's server formats with where the project has no Prettier configuration (VS Code's Prettier keys: `weep.prettier.svelteSortOrder`, `weep.prettier.singleQuote`). Not Fleet's `prettier.mode`, `prettier.applicableFilesGlob` or `prettier.specificBinary`, which say when WEEP runs Prettier itself |
| `WEEP_TEST_SVELTE4` | environment variable, for tests | A `node_modules` holding `svelte@4`, linked into the Svelte 4 project of `weep-lsp`'s `frameworks::svelte` tests; without it that test skips |
| `weep.astro.*` | settings, a prefix | Astro's server's `astro` section |
| `weep.tailwindCSS.*` | settings, a prefix | Tailwind's server's `tailwindCSS` section (VS Code's keys: `weep.tailwindCSS.classAttributes`, `weep.tailwindCSS.lint.cssConflict`; the server's own defaults under them). Its `editor` section is Fleet's own `editor.*` keys (`editor.tabSize`), no key of WEEP's |
| `weep.http.*` | settings, a prefix | The `http` section Vue's and Astro's servers read a component's `http:`/`https:` files through: `weep.http.proxy` defaults to a proxy no one listens on (`http://127.0.0.1:9`), dropped when the user's own `weep.json.schemaDownload.enable` is on. `weep.http.proxy` is taken from the user's own settings only (`USER_ONLY`). The same proxy is set as the server process's `HTTP_PROXY`, `HTTPS_PROXY`, `http_proxy` and `https_proxy` (and `NO_PROXY` removed), which request-light reads until the section is asked for (step 7's review); with downloads on and no proxy of the user's the environment is left as it is |
| `WEEP_TEST_NODE_MODULES` | environment variable, for tests (the web pack's) | Also: a `node_modules` holding a framework's server (`@vue/language-server`, `svelte-language-server`, `@astrojs/language-server`, `@tailwindcss/language-server`, each with `typescript@6`) for `weep-lsp`'s `frameworks::*` tests; without it they look on `PATH`, else skip |
| `WEEP_TEST_VUE2_NODE_MODULES` | environment variable, for tests | A `node_modules` holding `vue@2.7`, for `weep-lsp`'s `frameworks::vue` Vue 2 test (the v3 servers on an Options API component); without it that test skips |
| `weep.fragment` | a tree-sitter injection property, `(#set! weep.fragment)` | WEEP's own, in `weep-syntax`'s injection queries (`layers.rs`): the layer is a piece of an expression in the host's markup (Vue's directive values, Svelte's and Astro's `{…}`), its syntax errors no problems and its comment marks the host's. Not a setting or an action; listed as a `weep.` name of WEEP's own |

## The Python pack (`docs/python.md`)

Fleet has the run.json types `python` (`file`, `module`, `arguments`) and `python-tests`
(`targets`, `targetType`, `testFramework`, `arguments`), `python.interpreters`,
`python.extraPaths` and `toolchains` (its `documentation.yaml`, `settings.txt`), so those are
Fleet's and WEEP reads them verbatim (`python.extraPaths` goes on `PYTHONPATH` for the two
types' runs, debugging and Coverage, and into the type checker's and Ruff's settings;
`python.useCommonExtraPaths`, `python.terminal.activateVirtualEnv`, `poetry.executable`,
`pipenv.executable` and `conda.executable` are read too, the last three from the user's own
settings alone, 2026-12-22). Fleet has no key for the type checker's or Ruff's settings, the test
reporters or the debug adapter: those below are WEEP's own. Until the console (2026-12-22) no
action id was added: the Tests tool's, the debugger's and `reformat-code` carried the pack. The
console has Fleet's `python/console/new-tool` and `python/console/jump-to-tool` and adds the
three `weep/python/console/` actions below.

| Id | Kind | Does |
|---|---|---|
| `weep.basedpyright.*` | settings prefix | basedpyright's own section (`basedpyright`, and `basedpyright.analysis` asked as a path into it): `weep.basedpyright.analysis.typeCheckingMode` and the rest |
| `weep.python.*` | settings prefix | The `python` section the type checker asks for (`python.analysis.*` is Pyright's own section for its settings). Not Fleet's `python.*`, which are the interpreter's and the runs' |
| `weep.pyright.*` | settings prefix | The `pyright` section (`disableLanguageServices` and the like) |
| `weep.ruff.*` | settings prefix | Ruff's settings by Ruff's own names (`lint.select`, `configuration`, ...), sent as `initializationOptions.settings` at its start (Ruff asks for none and passes over a change, so a change restarts it; 2026-12-22); Ruff's editor settings come before the project's `ruff.toml` |
| `servers/pyright`, `servers/ruff` | folders in WEEP's config folder | Where a click installs basedpyright (npm) and Ruff (uv, its programs in `bin`) |
| `adapters/debugpy` | folder in WEEP's config folder | Where debugpy is installed on the user's click when the workspace's interpreter has none (since 2026-12-22: `uv pip install --no-python-downloads --python <interpreter> --target <folder> debugpy`, else `<interpreter> -m pip install --target <folder> debugpy`; once, never updated); a debugpy put there by hand is found the same way |
| `weep.python-attach` | run.json type | Attaches debugpy to a debuggee that listens (`python -m debugpy --listen [host:]port ...`, `debugpy.listen()`); Fleet 1.48 has no Python attach type. Fields as VS Code's for the same request: `host` (default `127.0.0.1`), `port`, `pathMappings` (`[{"localRoot", "remoteRoot"}]`, a relative `localRoot` from the workspace's root, Fleet's variables expanded). Debug only (Run says WEEP cannot run it, as `nodeAttach`); needs no debugpy in the workspace's interpreter (the debuggee's adapter is spoken to) |
| `test-reporters/weep_pytest.py`, `weep_unittest.py`, `weep_protocol.py` | files in WEEP's cache folder | WEEP's pytest plugin (`-p weep_pytest`) and unittest runner (`python -m weep_unittest`), the folder first on the run's `PYTHONPATH`; the records' `runner` is `"pytest"` or `"unittest"` |
| `uv:<name>`, `pyenv:<name>`, `asdf:<version>`, `mise:<version>`, `conda:<name>` | `toolchains` keys | An interpreter a manager installed, by the manager's name for it; any other by its folder or file |
| `weep.pypi.registryLookups` | setting, bool, default `false` | Lets WEEP ask PyPI (`https://pypi.org/simple/<name>/`, the simple API's JSON form) for the releases of the projects a `pyproject.toml` or requirements file lists (rung 5, as `weep.npm.registryLookups`). Read from the user's own settings. Never for a project that names another index, a name `[tool.uv.sources]` gives a source, the project's own name, a URL or a path. Its Settings row ("Look up packages on PyPI", beside npm's) shows only where the `pyproject` build tool is present |
| `pypi/` in WEEP's cache folder | file location | Earlier PyPI answers, `pypi/simple/<name>.json` (PEP 503's name), keeping only the versions and which are yanked |
| `pyproject` | build tool name | The Python row's `build_tool` (`weep-pyproject`): the build tool's tool ("Python") and Coverage. A manifest help registered under the same name is found by it |
| `weep/python/console/send` | action, no chord; editor | The console (`docs/python.md`, "The console"): the editor's selection (its common indent taken off), else the statement at the caret, run in the focused or last used Python console, else a new one. With no selection the caret then moves to the next statement's first line (2026-12-24; F#'s `weep/fsharp/interactive/send` too). "Send to Python REPL" in Actions and in a Python file's editor menu. Fleet 1.48 has the console's `python/console/new-tool` and `jump-to-tool` and no id for sending code to it |
| `weep/python/console/interrupt` | action; in a console Ctrl+C with nothing selected | SIGINT to the console's process group: the running entry ends in `KeyboardInterrupt`; between entries the lines being typed are dropped |
| `weep/python/console/restart` | action, no chord | The console's process (and what it started) killed and a new interpreter started in the same tab; the band's "Restart" link |
| `ReplConsole` | key context | The console's view (`repl_tool.rs`), where Ctrl+C is bound to `weep/python/console/interrupt` |
| `\x00\x1bWEEP:<kind>:<length>\n` | the console's protocol (`weep-repl/src/frame.rs`) | What WEEP's driver writes on the interpreter's standard output: `r` ready (its version line), `o` and `e` what the code wrote to `sys.stdout` and `sys.stderr`, `i` a line asked (`input()`'s prompt), `d` an entry's end (`ok`, `error`, `interrupted`). To the driver, on standard input: `x <length>\n<code>` runs code, `l <length>\n<line>` answers `input()`. The driver is `-c` code, never a file. 2026-12-24: `t <length>\n<text>` asks what completes the text's last word, answered by the frame `c` (the word, then a name a line; `rlcompleter` on the live namespace) |
| `weep.console.keepHistory` | setting, bool, default `true` | A console's entries kept between runs of WEEP (every language's console: Python's, F# Interactive's). `false` in the user's own settings or in the workspace's: no file is read or written. No Settings row (2026-12-24) |
| `console-history/<language>/<folder>-<hash>.txt` | folder in WEEP's config folder | A console's history, a file per language's id and workspace root (the root's last folder, every character but letters, digits, `.` and `-` as `_`, at most 64 bytes, then the first 16 hexadecimal digits of the SHA-256 of the root's path): an entry a line (`\n` and `\\` escaped), the last 1000 read, cut back when past 2000 lines; no entry over 16 KiB, no answer to `input()`, nothing typed while an entry runs; mode 0600 on Unix (`weep-repl/src/history.rs`) |
| `buildChoicesByTool.pyproject` (and the older `buildChoices.pyproject`) | key in `layout.json` | The extras and dependency groups chosen per package (`{"<folder>": {"extras": [...], "groups": [...]}}`, `.` the project's own). Kept under its own key inside the value, as when `buildChoices` was one value a workspace: a value without it (cargo's features) is not taken |

## The C# and F# pack (`docs/csharp.md`)

Rung 0 (text) adds no action and no setting: the rows' ids (`csharp`, `fsharp`, `razor`) are
VS Code's and the servers', and Fleet's `dotnet/*` actions, `dotnet.*` keys and run.json types
come with the rungs that do what they name. Names of WEEP's own it adds:

| Id | Kind | What |
|---|---|---|
| `dotnet` | bundled pack id | The pack (decision 11), "C# and F#" in the Plugins tab, `packs/dotnet`; `weep.packs.disabled` takes it out whole |
| `weep.named-children` | a tree-sitter injection property, `(#set! weep.named-children)` | WEEP's own, in `weep-syntax`'s injection queries (`layers.rs`): the content node's own tokens stay in the layer's ranges and only its named children are left out (Razor's elements: their `<`, `>`, `</` HTML's, their `@` expressions and Razor attributes the host's); a combined layer's ranges are put in the text's order. Not a setting or an action |
| `type.value`, `function.static` | highlight capture names | `weep-syntax`'s capture table (`CAPTURES`): a C# struct's or enum's name where declared, painted `identifier.typeParameter` (the colour Fleet gives it), and an F# static member's, painted `identifier.method.static`. Capture names, not keys: the keys are Fleet's |
| `fsharp_signature` | grammar name | The F# row's signature twin (`.fsi`), chosen by the file's extension (`weep_syntax::Language::from_path`); no row names it |
| `weep/file-csharp`, `weep/file-fsharp`, `weep/file-razor` | icon names | WEEP's own outline drawings, a C and an F with a sharp and an `@` (`crates/weep/assets/icons/weep/`) |

Rung 1's shared .NET plumbing (`docs/csharp.md`, "Rung 1: the shared .NET plumbing"):

| Id | Kind | What |
|---|---|---|
| `weep.csharpier.mode` | setting, `"Auto"`, `"Disabled"` or `"Enabled"`, default `"Auto"` | Whether WEEP runs CSharpier on reformat (and on save with `editor.formatOnSave`): where the project has it (a local tool its `.config/dotnet-tools.json` or `dotnet-tools.json` lists, restored; or a `.csharpierrc`, `.csharpierrc.json`, `.csharpierrc.yaml` or `.csharpierrc.yml` beside a `csharpier` on `PATH`), never, or always. Fleet has no CSharpier key; named as `prettier.mode`. Its "On reformat" rows show only where a `.cs` file is |
| `weep.csharpier.applicableFilesGlob` | setting, glob, default `"{**/*,*}.cs"` | The files CSharpier runs on, relative to the workspace's root, as `prettier.applicableFilesGlob` |
| `weep.csharpier.specificBinary` | setting, path, default `""` | A `csharpier` program the user names, as `prettier.specificBinary` |
| `environment` | a `[[server]]` field of the pack format (`docs/plugins.md`), and a key of a `[[formatter]]`'s `runs.cli` | The family of tools whose environment a server's or a formatter's process gets: `"dotnet"` (`weep_toolchain::environment_of`, `weep_toolchain::dotnet::environment`). Not a setting |
| `dotnet` | `into_folder`'s `manager` | The third install manager (decision 9): `dotnet tool install --tool-path servers/<row> <id> [--version <v>]` on the click, one package, a pin written `<id>@<version>`; the shim found in the folder itself |
| `source = "dotnet_tool"`, `configs` | keys of a `[[formatter]]`'s `runs.cli` | Where a project's own copy of the tool is (a .NET local tool, run as `dotnet tool run <command> --`; `npm` by default), and the configuration files that make the one on `PATH` the project's |
| `servers/<row>` (a .NET tool) | folder in WEEP's config folder | Where a click installs a .NET tool server (the sibling lanes' rows): its shim at the top, the package under `.store/` |
| `/tmp/weep-<uid>` | folder | The short `TMPDIR` of every .NET process WEEP starts where the inherited one would push .NET's sockets past 107 bytes (Linux; 103 on macOS); made once a run, mode 0700, refused unless the user's own and no link |

Rung 1, F#'s server (`docs/csharp.md`, "Rung 1: F#'s server"):

| Id | Kind | What |
|---|---|---|
| `fsautocomplete` | server row id | FsAutoComplete, F#'s only server (`packs/dotnet/languages.toml`) |
| `weep.fsautocomplete.*` | settings prefix | FsAutoComplete's settings, sent as its `initializationOptions` and pushed as its `FSharp` section (it never asks): `weep.fsautocomplete.inlayHints.typeAnnotations`, `weep.fsautocomplete.enableAnalyzers` and the rest of its keys, matched without regard to case. WEEP's defaults: `AutomaticWorkspaceInit` on, `EnableAnalyzers` and `GenerateBinlog` off |
| `weep.http.*` | settings prefix (the web pack's, reused) | FsAutoComplete's process runs with the dead proxy too (its row's `http` section), so Source Link's fetches and a script's `#r "nuget: ..."` restore reach no network unless the user's own `weep.json.schemaDownload.enable` is on |
| `cache/server-state/<row>/<root>-<hash>/` | file location | A server's own state folder, one per server row and root, in WEEP's cache folder (the temporary folder's `weep/` where there is none): FsAutoComplete's `--state-directory`, whose default is the project. A row names the argument in `state_folder_arg` |
| `state_folder_arg`, `semantic_keys` | language table fields (`[[server]]` keys of a pack) | The argument a server takes its state folder after; a server's own rules for its semantic tokens before the common mapping onto Fleet's keys (`kind`, `modifier`, `key`; `*` any kind, no key the grammar's colour) |

Rung 1, C#'s server (`docs/csharp.md`, "Rung 1: C#'s server"):

| Id | Kind | What |
|---|---|---|
| `roslyn` | server row id | C#'s server: roslyn-ls (`roslyn-language-server`, nixpkgs' `Microsoft.CodeAnalysis.LanguageServer`), else csharp-ls (`packs/dotnet/languages.toml`) |
| `weep.roslyn.*` | settings prefix | roslyn-ls' options, answered to its `workspace/configuration` by their own names as it asks them, the `\|` kept: `weep.roslyn.csharp\|inlay_hints.csharp_enable_inlay_hints_for_types`, `weep.roslyn.projects.dotnet_enable_automatic_restore`, `weep.roslyn.navigation.dotnet_navigate_to_source_link_and_embedded_sources`, `weep.roslyn.csharp\|background_analysis.dotnet_analyzer_diagnostics_scope` and the rest of the 41 it asks for (listed in `docs/csharp.md`). WEEP's defaults: no restore of its own, no Source Link, decompiled sources on, parameter-name and type hints on |
| `weep.csharp-ls.*` | settings prefix | csharp-ls' `csharp` section (`weep.csharp-ls.applyFormattingOptions`, `weep.csharp-ls.analyzersEnabled`, ...) |
| `weep.http.*` | settings prefix (the web pack's, reused) | C#'s server runs with the dead proxy too (its row's `http` section): Source Link turned on, or MSBuild's NuGet SDK resolver, reaches no network unless the user's own `weep.json.schemaDownload.enable` is on |
| `cache/server-documents/<row>/<the URI's path>` | file location | A document a server hands out that is no file (csharp-ls' `csharp:` decompiled types, roslyn-ls' `roslyn-source-generated:` sources), its text kept in WEEP's cache folder as a read-only file and opened there |
| `open_projects`, `logged`, `documents`; `ends` | language table fields (`[[server]]` keys of a pack; `open_projects` a program's); a key of a `Reworded` entry | What a program is told to load (`solutions`, `solution_method`, `projects`, `projects_method`); a server's log lines said to the user once a session (`starts`, `ends`, `says` with `{}` for the middle); a server's documents that are no files (`scheme`, `request`, `uri_at`, `text`) |

Rung 2, the SDK and the runs (`docs/csharp.md`, "Rung 2: run"). Fleet's own taken: the key
`dotnet.dotnetCli` (the selector's further installs, each a `dotnet` executable or its folder;
a lone path too) and the run.json types `dotnet` and `dotnet-launch-settings` with their fields
(`projectPath`, `solutionPath`, `targetFramework`, `args`, `profileName`). WEEP's own:

| Id | Kind | What |
|---|---|---|
| `dotnet` | toolchain kind (`toolchains` entry's `kind`) | The .NET SDK (decision 7, `weep_toolchain::dotnet::sdk`): its key an install root (the folder of a `dotnet` with its `host/fxr`), whose `dotnet` runs first on `PATH` and as `DOTNET_ROOT` for every process under the workspace; the SDK of that install is the host's to pick from `global.json`. The item reads ".NET 10.0.404", ".NET 99.0.100: not installed" for a `global.json` no SDK satisfies; "Select .NET SDK...", "Add .NET SDK..." (estimates) |
| `weep.dotnet-fsi` | run.json type | An F# script: `dotnet fsi <file> [<arguments>]`; fields `file`, `arguments` (Fleet's `python` row's names), and Fleet's common ones; run in the script's folder by default. Fleet has none |
| `weep.dotnet-file` | run.json type | A file-based C# program (SDK 10): `dotnet run --file <file> --no-restore [-- <arguments>]`; fields `file`, `arguments`; run in the file's folder by default |
| `weep.dotnet-watch` | run.json type | `dotnet watch --project <projectPath> --no-restore --no-hot-reload [--framework <targetFramework>] [--launch-profile <profileName> \| --no-launch-profile] [-- <args>]`; Fleet's `dotnet` fields, and WEEP's `noHotReload` (default `true`: no Hot Reload armed unasked; `false` runs Hot Reload with `--non-interactive`) |
| `noHotReload` | a field of `weep.dotnet-watch` rows | Above. Not a setting |

Rung 3, the tests (`docs/csharp.md`, "Rung 3: tests"). Fleet's own taken: the run.json type
`dotnet-test-experimental` with its fields as Fleet 1.48's `documentation.yaml` names them
(it says nothing more of them; read as their names say): `path` (a project, solution or
folder), `testId` (one test's full name), `namespace` (the tests whose full name starts with
it), `category`, `targetFramework`, `items` (`path`, `namespace`, `category`: more of the
same path, any of which), and `pathType`, `provider`, `list`, `groupings` kept and not read.
WEEP's own:

| Id | Kind | What |
|---|---|---|
| `dotnet-test` | test runner name (a `test_runners` entry of `packs/dotnet`) | `dotnet test` through VSTest, its console lines and TRX files (`weep_run::testing::dotnet`), on C#'s and F#'s rows |
| `test-reports/weep-dotnet-<pid>-<n>/` in WEEP's cache folder | file location | A Tests tool run's `--results-directory`: its TRX files (`LogFilePrefix=weep`), each read when its `Results File:` line comes, the folder removed at the run's end. Never the project's `TestResults` |
| `WEEP_TEST_NUGET_PACKAGES` | environment variable, for tests | A NuGet global packages folder holding Microsoft.NET.Test.Sdk, xunit 2, xunit.runner.visualstudio, xunit.v3, NUnit, NUnit3TestAdapter, MSTest.TestAdapter and MSTest.TestFramework, primed once from nuget.org; `weep-run`'s `testing::dotnet` tests against the real frameworks restore from it offline and skip with a message (saying how to prime it) without it |

Rung 4, the debugger (`docs/csharp.md`, "Rung 4: debug"). Fleet's own taken: the run.json
types `dotnet`, `dotnet-launch-settings` and `dotnet-test-experimental`, now debugged. No action
id or setting is added; WEEP's own:

| Id | Kind | What |
|---|---|---|
| `netcoredbg` | adapter name (the `adapter` of `packs/dotnet`'s C# and F# rows) | netcoredbg on its pipes (`weep_dap::dotnet`): `netcoredbg` on `PATH`, else the pinned release in WEEP's adapters folder |
| `adapters/netcoredbg/3.1.3-1062/` in WEEP's config folder | file location | netcoredbg's release for this system (Linux x64 and arm64, macOS x64, Windows x64), unpacked whole on the user's click after its size and SHA-256 were checked (`netcoredbg/netcoredbg[.exe]` in it). Never updated |
| `dotnet-debug/build-<pid>-<n>.json` in WEEP's cache folder | file location | The answer of a debug build (`-getResultOutputFile`): the target's path, read once and removed |
| `VSTEST_HOST_DEBUG` | environment variable, VSTest's own | Set to `1` on the `dotnet test` of a debugged test: its host prints its process id and waits for netcoredbg |

Rung 5, the build tool (`docs/csharp.md`, "Rung 5: build"). Fleet's own taken:
`dotnet/open-solution`, `dotnet/set-solution`, `dotnet/close-active-solution`,
`dotnet/solution/build-solution`, `rebuild-solution`, `clean-up-solution` and `build-project`
(each `dotnet/solution-tree/*` twin a spelling of it), `dotnet/solution/jump-to-tool` and
`new-tool` as spellings of `weep/build/jump-to-tool`, and the keys
`dotnet.build.restoreBeforeBuild` (read from the user's own settings alone) and
`dotnet.build.parallelProcessCount`. WEEP's own:

| Id | Kind | What |
|---|---|---|
| `dotnet` | build tool name | The `build_tool` of the row `msbuild` (`weep-dotnet`): the build tool's tool (".NET", "Solutions") over a folder's solutions and project files, read as text. A manifest help registered under the same name |
| `msbuild` | language id | The solution and project files' row ("MSBuild", `packs/dotnet/languages.toml`): `.csproj`, `.fsproj` and `.slnx` as plain text with XML's comment marks; its manifests `*.sln`, `*.slnx`, `*.slnf`, `*.csproj`, `*.fsproj`; no toolchain kind, server, runner or adapter |
| `*.<extension>` | a `manifests` entry of the pack format (`docs/plugins.md`) | A manifest named after its project: any file name ending so, whatever the case (`weep_lang::manifest_named`). Not a setting |
| `weep.dotnet-build` | run.json type | `dotnet build`, `clean`, `restore` or `pack` of a solution, a project or a folder: `dotnet <verb> [<path>] [--no-restore] [--no-incremental] [-c <configuration>] --nologo -tl:off [<args>]`; fields `path` (none: the workspace's root), `action` (`build`, the default, `rebuild`, `clean`, `restore`, `pack`), `configuration`, and Fleet's common ones. `restore` is the one line that fetches |
| `action`, `configuration` | fields of `weep.dotnet-build` rows | Above. Not settings |
| `weep.dotnet.solution` | setting, a path against the workspace's root; a workspace's `.weep/settings.json` | The active solution: what Fleet's `dotnet/open-solution` and `dotnet/set-solution` write and `dotnet/close-active-solution` takes out. The build tool's tool notes it "active", Fleet's solution builds act on it, and a server told its projects opens it. Unset: the workspace's only solution, where it has one |
| `weep/dotnet/restore` | action | "Restore NuGet Packages": `dotnet restore` of the active solution in a run tab. The user's act; also the "Restore" link of a not-restored notice (a run's, a server's and, since the join, a test run's and the IL view's build's), on the project the notice names |
| `weep.nuget.registryLookups` | setting, bool, default `false`; the user's own settings alone | Lets WEEP ask nuget.org (its V3 API: the package base address, the registration, the autocomplete service) for the versions, deprecation and ids of the packages a project file names or the user types, and lets rung 6's packages' check run (`dotnet list package`, which asks the project's sources). One key, one accessor (`weep_settings`' `weep_nuget_registry_lookups`, the manifest help's `lookups_key`) and one sources rule for both: never for a project whose `NuGet.Config` chain names another source (the help also: whose file sets `RestoreSources`). Off: nothing is sent; kept answers and the global packages folder still complete versions, and the packages' tool says lookups are off |
| `nuget/` in WEEP's cache folder | file location | nuget.org's answers, a file a package (`<id>.json`), taken as fresh for 30 minutes |
| `MSBUILDDISABLENUGETSDKRESOLVER` | environment variable, MSBuild's own | Set to `1` on a `dotnet` line WEEP composes with `--no-restore` (or `clean`) while a project it stands for names an SDK that is neither the install's nor in the global packages folder: MSBuild's NuGet SDK resolver then fetches nothing (`weep_run::dotnet::sdks`) |
| `weep-dotnet-cover-<pid>-<n>/` in the temporary folder | file location | A coverage run's `--results-directory`: coverlet's Cobertura reports, read and removed |
| `weep/dotnet` | icon | WEEP's own drawing for a .NET solution in the build tool's tool; `N` in the tui skin |

Rung 6, four of Rider's own (`docs/csharp.md`, "Rung 6: IL, traces, JSON, the test jump",
branch `lane/dotnet6a`). Fleet 1.48 has no id for any of them (its 26 `dotnet/*` actions are the
solution's, the build's and the engine's); WEEP's own:

| Id | Kind | What |
|---|---|---|
| `weep/dotnet/show-il-code` | action, no chord | "Show IL Code": the active C# or F# file's project built (`dotnet build --no-restore`, rung 4's line), then `ilspycmd --disable-updatecheck -il` on its assembly, opened read-only at the `.class` header of the type under the caret (`weep_run::dotnet::ilspy`, `workspace/dotnet_tools.rs`). Offered where a C# or F# file is in the workspace (`pack::LANGUAGE_ACTIONS`, a start named with both languages offered where either is) |
| `weep/dotnet/show-decompiled-code` | action, no chord | "Show Decompiled C#": the same, ilspycmd's C# of the type under the caret (`-t <metadata name>`), else of the whole assembly, opened read-only in C#'s colours at the type's declaration |
| `weep/dotnet/paste-json-as-classes` | action, no chord | "Paste JSON as Classes": the clipboard's JSON as C# classes at the caret of a C# file (`weep_run::dotnet::json_classes`), `using System.Text.Json.Serialization;` put with the file's usings where a property keeps its key by `[JsonPropertyName]`; one undo step. Offered where a C# file is |
| `weep/dotnet/paste-json-as-records` | action, no chord | "Paste JSON as Records": the same as positional records (`[property: JsonPropertyName(...)]`) |
| `weep/goto-test` | action, no chord (IntelliJ's Go to Test, Ctrl+Shift+T, is Fleet's `tabs/reopen-closed-tab`, kept by Fleet's `intellij` preset, so `intellij-weep.json` cannot take it) | "Go to Test or Tested Code": from the type under the caret (else the file's name) to the files of its tests by the row's naming rule, or from a test to what it tests (`workspace/test_jump.rs`, `weep_search::counterpart`); one found opens at the type, several are a list, none is said. A common tool: offered where a language present names its tests (`pack::GOTO_TEST`) |
| `test_names` | language row field (pack format) | How a test is named from what it tests, each with `{}` for the tested name: `packs/dotnet`'s C# and F# rows `["{}Tests", "{}Test"]` |
| `output_links` | language row field (pack format) | The places a language's tools print their own way, regular expressions with the groups `path` and `line` (and an optional `column`), made links in the run, debug and Tests tool output and the terminal while the language is present (`weep_terminal::links::LineForm`): `packs/dotnet`'s `\bin (?P<path>\S.*?):line (?P<line>\d+)`, a .NET stack frame, and MSBuild's `<path>(<line>,<column>)` |
| `manifests_beside` | language row field (pack format) | Files that get the row's manifest help only while one of its `manifests` is present, and bring nothing alone: `packs/dotnet`'s `msbuild` row, `Directory.Packages.props`, `Directory.Build.props`, `Directory.Build.targets` |
| `project_said` | `[[server]]` key (pack format) | A server's notification that names a loaded project, read to say what the project lacks: `method`, `content` (a field holding JSON text), `kind_at` and `kind`, `path_at`, `lacks` (a file beside the project), `empty_at` (a list that is empty when it is really lacking), `says` with `{}` for the project: `packs/dotnet`'s FsAutoComplete, a project not restored |
| `tools/ilspycmd/` in WEEP's config folder | file location | ilspycmd installed on the user's click by `dotnet tool install --tool-path` (the .NET tool `ilspycmd`, whatever nuget.org's newest is; 11.3.0 on 2026-12-22), looked in before `PATH`; never updated. One rule with `dotnet-ef`'s: `tools/<tool>/`, below |
| `decompiled/<assembly>-<hash>/<type>.il`, `<type>.cs`, `<assembly>.il`, `<assembly>.cs` in WEEP's cache folder | file location | The IL and decompiled C# documents, written again at each show and opened read-only; `decompiled/build-<pid>-<n>.txt` the build's answer (the assembly's path), read once and removed |

Rung 6, Rider's own (`docs/csharp.md`, "Rung 6: F# Interactive, EF, packages, the fix's
preview"; the `dotnet6b` lane). Fleet has no id for any of these (`actions.txt` has none for F#
Interactive, EF Core or NuGet's checks); the fix's preview is Fleet's `show-quick-fixes-preview`
with its two `quickFixes.preview.*` keys, already taken. WEEP's own:

| Id | Kind | What |
|---|---|---|
| `weep/fsharp/interactive/new-tool` | action, no chord | A new F# Interactive console (`dotnet fsi`) in the bottom panel, its process started now; only where an F# file is |
| `weep/fsharp/interactive/jump-to-tool` | action, no chord | The focused or last used F# Interactive console, else a new one |
| `weep/fsharp/interactive/send` | action, no chord; editor | The selection (its common indent taken off), else the caret's line with the lines indented under it and its attributes, led by F#'s line directive (`# <line> @"<file>"`) so errors name the file; to the focused or last used console, else a new one. "Send to F# Interactive" in Actions and an F# file's editor menu (Rider's "Send Line" and "Send Selection" in one) |
| `weep/fsharp/interactive/interrupt` | action; in a console Ctrl+C with nothing selected | SIGINT to the console's process group: F# Interactive stops the running entry ("- Interrupt") |
| `weep/fsharp/interactive/restart` | action, no chord | The process killed and a new `dotnet fsi` started in the same tab |
| `F# Interactive` | tool (`Tool::FsharpConsole`) | The console's tab, as the Python console's; offered only where an F# file is |
| `weep/dotnet/packages/check` | action, no chord | Shows the NuGet Packages tool and checks its target (the active solution, `weep.dotnet.solution` or the only one, else the active file's project, else the one project, else the prompt's choice) with `dotnet list package --vulnerable --include-transitive`, `--deprecated`, `--outdated`, each `--format json --no-restore` under the resolver's guard; only while `weep.nuget.registryLookups` is on, and only for a target whose `NuGet.Config` chain names nuget.org alone (the package help's rule; else "Another package source"). Offered where a solution or project file, or a C# or F# file, is |
| `weep.dotnet-packages-check` | the `type` of what the .NET build tool's "Check Packages" launches (`weep_dotnet::project::CHECK_PACKAGES_TYPE`) | Not a run.json type and never written: the mark by which the app checks the clicked solution's or project's packages in the NuGet Packages tool in place of a run (`pack::packages_check`). The row action's id in the tree is `packages` |
| `weep/dotnet/packages/jump-to-tool` | action, no chord | Shows the NuGet Packages tool |
| `NuGet Packages` | tool (`Tool::DotnetPackages`) | The list of a project's or solution's vulnerable, deprecated and outdated packages (`packages_tool.rs`); offered where a C# or F# file is |
| `weep.nuget.registryLookups` | setting, boolean, default `false`, the user's own settings only | Decision 8's key, read here by the packages' check (rung 5's NuGet help reads the same; same name, so the join unifies them). Off: nothing is asked of any package source |
| `NuGet` | problems source (`problem_store`'s server key) | The packages' check's vulnerable and deprecated packages in the Problems tool on their reference's line; a vulnerability with NuGet's own audit code by severity (`NU1901` to `NU1904`) |
| `weep/dotnet/ef/migrations-add`, `migrations-list`, `migrations-remove`, `migrations-script`, `database-update`, `database-drop`, `dbcontext-list`, `dbcontext-info` | actions, no chord | EF Core's commands through `dotnet-ef` on a project that references EF Core (chosen in the prompt among several): `dotnet build <startup> --no-restore`, then `dotnet-ef <command> [<prompt's words>] --project <p> --startup-project <s> --no-build --no-color` in a run tab; `migrations-add`, `database-update` and `migrations-script` ask their argument (and any further options) in the prompt; `database-drop` asks in the confirm dialog and passes `--force` |
| `tools/<tool>/` in WEEP's config folder | file location | The one folder rule for a .NET tool WEEP installs on the user's click that is no language server (the join of the pack's lanes, 2026-12-22; `weep_run::dotnet::tool_folder`): `tools/dotnet-ef/` (the lane had `servers/dotnet-ef`) and `tools/ilspycmd/`, each by `dotnet tool install --tool-path tools/<tool> <tool>`, never updated. `dotnet-ef` is looked for there after a project's local tool and before `PATH`, `ilspycmd` there before `PATH`. A language server's install stays in `servers/<row>` |
| `WEEP_TEST_EF_PACKAGES` | environment variable, for tests | A NuGet packages folder primed once from nuget.org with Microsoft.EntityFrameworkCore.Sqlite and .Design 10.0.2; `weep-run`'s `dotnet::ef` test against the real `dotnet-ef` restores its SQLite fixture from it offline |
| `WEEP_NUGET_ONLINE` | environment variable, for tests | `1` lets `weep-run`'s `dotnet::packages` test restore a fixture from nuget.org and run the three checks there; without it the test skips |

## The Go pack (`docs/go.md`)

Rungs 0, 1, 2 and 5 add no action. Fleet's `go.imports`, `go.imports.params`, `go.roots` and the
run.json types `go` and `go-test` are Fleet's and come with the rungs that do what they name
(`go.imports` and `go.imports.params` since the leftovers pass, 2026-12-24: the "On reformat"
row `goimports`, below).
The rows' ids `go`, `go.mod`, `go.work`, `go.sum` are VS Code's and gopls'. Names of WEEP's own:

| Id | Kind | What |
|---|---|---|
| `go` | bundled pack id | The pack, "Go" in the Plugins tab, `packs/go`; `weep.packs.disabled` takes it out whole |
| `gomod`, `gowork`, `gosum` | grammar names | The module files' grammars (`crates/tree-sitter-go-modules`), named by the rows `go.mod`, `go.work`, `go.sum` |
| `go.tag` | highlight capture name | `weep-syntax`'s capture table: a struct field's tag, painted Fleet's `metadata.structTag.key.go` (its first value laid over it in Fleet's `metadata.structTag.value.go`, the leftovers pass) |
| `Go Checksums` | row name | `go.sum`'s name in the status bar (Fleet showed "Plain Text") |
| `weep.gopls.*` | settings prefix | gopls' own settings by their names (`weep.gopls.hints.parameterNames`, `weep.gopls.semanticTokens`, `weep.gopls.gofumpt`), its `workspace/configuration` section `gopls` and its `initializationOptions`; the row's defaults turn the two vulnerability lenses and the question about vulnerabilities (`vulncheck`) off; `weep.gopls.env`, `weep.gopls.buildFlags`, `weep.gopls.vulncheck` and `weep.gopls.codelenses` read from the user's own settings alone (`servers::USER_ONLY`) |
| `servers/gopls` | folder in WEEP's data folder | Where the click's `go install` puts gopls (`GOBIN`) |
| `go` | install manager (`into_folder.manager`) | `go install <path>@<version>` with `GOBIN` the row's folder, `GOTOOLCHAIN=local`, no `GOFLAGS`, `GOWORK=off` (`weep_lsp::servers::install_args`, `weep_toolchain::go::install_environment`) |
| `go` | environment family (`environment = "go"`) | `GOTOOLCHAIN=local`, `GOPROXY=off` on every Go process WEEP starts (`weep_toolchain::go::environment`) |
| `program_folders` | server row field (pack format) | Folders a language's installer puts programs in, looked in after `PATH`: `$NAME`, `~` expanded (gopls' `$GOBIN`, `$GOPATH/bin`, `~/go/bin`) |
| `weep/file-go` | icon name | WEEP's own outline, a G and an o (`crates/weep/assets/icons/weep/`) |
| `go` | toolchain kind (`toolchains` entry's `kind`) | The Go toolchain (rung 2, `weep_toolchain::go::toolchain`): its key a GOROOT, whose `bin` runs first on `PATH`, with `GOROOT` and `GOTOOLCHAIN=local`, for every process under the workspace; its list key Fleet's `go.roots`. The item reads as `go version` ("Go go1.26.10 linux/amd64"); "Select Go SDK...", "Add Go SDK..." (estimates) |
| `gomod` | build tool name | The Go row's `build_tool` (rung 5, `weep-gomod`): the build tool's tool ("Go", "Modules") over `go.mod` and `go.work`. A manifest help registered under the same name is found by it |
| `weep.go.registryLookups` | setting, bool, default `false` | Lets WEEP ask the module proxy `GOPROXY` names (proxy.golang.org by default) for the versions, retractions and deprecation of the modules a `go.mod` requires (rung 5, as `weep.pypi.registryLookups`). Read from the user's own settings. Never for a path `GOPRIVATE` or `GONOPROXY` names, a replaced requirement or a path with no dot in its first element, nor with `GOPROXY` `off` or `direct` first. Its Settings row ("Look up modules on the Go module proxy", beside PyPI's) shows only where the `gomod` build tool is present |
| `goproxy/` in WEEP's cache folder | file location | Earlier module proxy answers, `goproxy/modules/<escaped path>.json` (each `/` written `!!`), the versions, `@latest`, retractions and deprecation, used for 30 minutes |

The leftovers pass (`docs/go.md`, "The leftovers pass", `lane/go-left`, 2026-12-24). Fleet's
own taken: the settings `go.imports` (a boolean; off where not set, WEEP's estimate) and
`go.imports.params` (a string of words or a list of them), the theme keys
`comment.buildConstraint.go` and `metadata.structTag.value.go`. No action id or settings key of
WEEP's own. WEEP's own names:

| Id | Kind | What |
|---|---|---|
| `goimports` | formatter row id (`packs/go`) | The "On reformat" row behind Fleet's `go.imports`: gopls' code action `source.organizeImports` after its formatting, on Reformat Code and on a save with `editor.formatOnSave`; named "gopls (imports)" in messages |
| `mode_switch` | formatter row field (pack format) | The row's `mode_key` holds a boolean, not one of Fleet's three modes: `true` runs the tool on every file its glob takes, `false` never; its Settings row is a checkbox |
| `glob_key` left out | formatter row field (pack format) | A tool with no glob key of its own: `glob_default` is its glob |
| `params_key`, `params` | formatter row fields (pack format) | Fleet's key for more arguments of the tool, and for a server's tool the arguments that are settings of its server, `{ flag = "-local", setting = "local" }`: goimports' `-local <prefixes>` under `go.imports.params` is gopls' `local`, unless `weep.gopls.local` says it |
| `go generate: <command>` | run configuration name | What a run icon on a `//go:generate` line starts, in memory: a `command` row of `go generate -run '^<the line>$' <file>` in the file's folder, `GOTOOLCHAIN=local` |
| "Organize imports", "goimports arguments", the sub-heading "Go" | Settings rows (On reformat) | WEEP's words for `go.imports` and `go.imports.params` (Fleet's page was not seen with them); shown where a `.go` file is |
| `Project::part_of` | build tool seam (`weep_cargo::build`) | The folder of a project's own part a file lies in (a `go.work`'s module): where Run with Coverage starts when no test row says where |

Rung 3, the tests (`docs/go.md`, "Rung 3: tests", `lane/go-test`). Fleet's own taken: the
run.json type `go-test` with `buildParams`, `goExecPath`, `testRunParams` and `testRunPattern`
as Fleet 1.48's `documentation.yaml` says them. No action id or settings key. WEEP's own:

| Id | Kind | What |
|---|---|---|
| `go-test` | test runner name (a `test_runners` entry of `packs/go`) | `go test -json` read live (`weep_run::testing::go`), on Go's row for Fleet's `go-test` type and any `command` row running `go test` |
| `(build failed)` | test row name | A package that did not build, as a failed row under its package with the compiler's lines; its rerun runs the package whole |
| `(package failed)` | test row name | A package that failed outside any test (its `TestMain`, a crash before the first test), with the package's output |
| ` (cached)` | suite label mark | After a package's label (`geo (cached)`) when `go test` answered it from its cache |
| `All tests in <module path>`, `Tests in <import path>` | offered row names | The `go-test` rows offered per module and per test package of a module with several (`weep_run::go_test::offered_test_rows`), written into run.json only on Edit |
| `WEEP_TEST_GOMODCACHE` | environment variable, for tests | A Go module cache holding `github.com/stretchr/testify@v1.10.0` and its requirements; `weep-run`'s `testing::go` runs testify for real with it (`GOPROXY=off`, `-mod=mod`) and skips with a message without it |

Rung 4 (the debugger, lane `go-debug`): no action and no setting. Names of WEEP's own:

| Id | Kind | What |
|---|---|---|
| `dlv` | adapter name (the row's `adapter`, pack format) | Delve's `dlv dap`, `weep_dap::DLV` (`weep_dap::go`) |
| `weep.go-attach` | run.json type | An attach to a headless Delve (`host`, default `127.0.0.1`; `port`; `substitutePath`, Delve's `[{"from", "to"}]`, `from` relative to the root) or to a local Go process (`processId`); Fleet's `go` type has no attach form. One of the `go` row's `run_types` with Fleet's `go` and `go-test` |
| `adapters/dlv` | folder in WEEP's config folder | Where the install link's `go install github.com/go-delve/delve/cmd/dlv@latest` puts `dlv` (`GOBIN`) |
| `__debug_bin` | file name | The program Delve builds for a `debug` or `test` launch, named by WEEP in the session's own folder (beside the socket), removed with it |

## YAML (`docs/yaml.md`)

Fleet 1.48 has text attribute keys for YAML (used under their names) and no settings key or
action, so these are WEEP's own.

| Id | Kind | What |
|---|---|---|
| `yaml` | bundled pack id, language row id (VS Code's), grammar name, server row id | `packs/yaml`; `weep.packs.disabled` takes it out whole |
| `weep.yaml.*` | settings, a prefix | The server's `yaml` section over WEEP's defaults (`validate`, `hover`, `completion` and `format.enable` true, `schemaStore.enable` false), under the server's own names (`weep.yaml.customTags`, `weep.yaml.schemas`, ...). `schemaStore`, `kubernetesCRDStore` and the addresses in `schemas` are read from the user's own settings only |
| `weep.yaml.schemas` | setting, an object of schema to files | yaml-language-server's `yaml.schemas`. A file outside the workspace is read only where the user's own settings name it (as they were when the server started) |
| `weep.json.schemaDownload.enable` | setting (the JSON server's, reused) | Lets the YAML server's schemas be fetched too, and turns SchemaStore's catalogue on for it unless the user's own `weep.yaml.schemaStore.enable` is `false` |
| `weep.http.*` | settings, a prefix (the web pack's, reused) | The server's `http` section, without the dead proxy: WEEP answers its requests |
| `node.confined` | environment name (a server row's `environment`) | A Node.js server that reads files of its workspace alone (`weep_toolchain::node::confined`) |
| `WEEP_READS` | environment variable of that process | What it may read, a JSON list of paths |
| `after_initialized` | key of a pack's `[[server]]` | Notifications sent after the handshake |

## Shell (`docs/shell.md`)

Fleet 1.48 has no key, action or theme key for a shell, so these are WEEP's own.

| Id | Kind | What |
|---|---|---|
| `shell` | bundled pack id | `packs/shell`; `weep.packs.disabled` takes it out whole |
| `shellscript`, `powershell` | language row ids (VS Code's) | Bash and its kin; PowerShell |
| `fish` | language row id | fish |
| `zsh` | pack, language row and grammar id | The Zsh pack, not bundled: hosted by weep.cc, installed by the user |
| `bash`, `fish`, `powershell` | grammar names | A pack's row names one by `grammar` |
| `bash` | server row id | bash-language-server |
| `weep.bash.*` | settings, a prefix | The server's `bashIde` section under its own names (`weep.bash.shfmt.caseIndent`, ...), over WEEP's defaults (`shellcheckExternalSources` false, `shellcheckArguments` `["--exclude=SC1091"]`). `shellcheckPath`, `shellcheckArguments`, `shellcheckExternalSources`, `shfmt.path`, `shfmt.additionalArguments`, `explainshellEndpoint` and `globPattern` are read from the user's own settings only |
| `interpreters` | key of a pack's `[[language]]` | The programs of a `#!` line that make a file with no extension the language's |
| `syntax_errors` | key of a pack's `[[language]]` | `false`: what the pack's grammar cannot read is no problem of the file |
| `path.only` | environment name (a server row's `environment`) | A server whose programs are looked for on `PATH` alone, not in the workspace (Windows) |

## The HTTP client (`docs/http.md`)

Fleet 1.48 has nothing for request files (no plugin, action, key, run.json type, file type or
text-attribute key: `docs/http.md`, "Sources"), so every name is WEEP's own. The file names
`http-client.env.json` and `http-client.private.env.json` are the format's.

| Id | Kind | What |
|---|---|---|
| `http` | bundled pack id | The pack, "HTTP Client" in the Plugins tab, `packs/http`; `weep.packs.disabled` takes it out whole |
| `http` | language row id, grammar name | `.http` and `.rest` files (VS Code's id for them), named "HTTP"; the grammar is WEEP's own, `crates/tree-sitter-http-request` |
| `weep.http` | run.json type | A request of a request file: `file` (relative to the root), `request` (a request's name, or `#3` for the third; without it every request of the file in order), `environmentName` (one of the file's environments; without it the workspace's chosen one; `environment` is Fleet's field for a row's variables). Run by WEEP itself as its launcher; never debugged |
| `--weep-http` | WEEP's own command line flag | WEEP as the launcher a `weep.http` row starts (`weep_http::launcher`): `--root`, `--file`, `--request`, `--environment`, and from the user's settings alone `--no-follow`, `--timeout`, `--outside-files`, `--system-environment`, `--ca-file` |
| `WEEP_HTTP_LAUNCHER` | environment variable | Another program as the launcher (the tests' and probes' way), as `WEEP_CMAKE_LAUNCHER` |
| `weep/http/select-environment` | action, no chord; workspace | Fleet's selector with the active request file's environments, "No Environment" first; also a click on the status bar's environment item. Offered where a request file is |
| `httpEnvironment` | key in `layout.json` | The workspace's chosen environment, its name alone |
| `weep.http.followRedirects` | setting, `true` | Whether a request follows a 3xx answer (a request's `@no-redirect` turns it off for itself) |
| `weep.http.timeout` | setting, seconds, unset = 60 | The wait for the connection and for the answer; a request's `@timeout` and `@connection-timeout` go over it; a day at most |
| `weep.http.filesOutsideWorkspace` | setting, `false`; the user's own settings alone | Whether a request's `< file` body may be a file outside the workspace |
| `weep.http.systemEnvironment` | setting, `false`; the user's own settings alone | Whether `{{$env.NAME}}` in a request reads this machine's environment variables |
| `weep.http.caFile` | setting, a path, unset; the user's own settings alone | A PEM file (`~/` or a whole path; a relative one is refused) of certificate authorities an HTTPS request trusts beside the system's own. The check itself is turned off only by `"SSLConfiguration": {"verifyHostCertificate": false}` in the chosen environment of `http-client.private.env.json` (the format's key), never by a setting |
| `weep/file-http` | icon name | WEEP's own outline, an arrow out over an arrow back (`crates/weep/assets/icons/weep/`) |
| `weep-http-inspections` | diagnostics source | A request file's `{{name}}` nothing gives a value, as a warning |
| `http-responses/` | folder in WEEP's cache | The response documents "Open response" writes, each gone with its tab, or at WEEP's next start if it was killed; `.in-use` and `.making` in it are lock files |

## jig (`docs/roadmap.md`, "jig, rungs 0 to 2")

| Id | Kind | What |
|---|---|---|
| `weep.jig` | run.json type | A recipe of a jigfile: `file` (the root jigfile, relative to the workspace's root; without it the one jig finds from the working folder), `recipe` (`build`, or `db::migrate` for a module's), `args` (its arguments, a list or one string; left out where the recipe needs some, the start asks), `yes` (`true`: a `[confirm]` recipe runs unasked, jig's `--yes`); Fleet's `workingDir` (without it the jigfile's folder) and `environment` |
| `jig` | build tool name | jigfiles as a tree of recipes (`weep_jig::JIG`) |
| `weep/file-jig` | icon name | WEEP's own outline, a j and a prompt's chevron (`crates/weep/assets/icons/weep/`) |

## Docker (`docs/docker.md`)

No action and no setting of WEEP's own: the actions `docker/jump-to-tool`, `docker/new-tool` and
`docker/item-context-menu/delete`, the run.json types `docker-build`, `docker-run` and
`docker-compose-up` and the setting `docker.executable.path` (here the user's own settings alone)
are Fleet's.

| Id | Kind | What |
|---|---|---|
| `docker` | bundled pack id | The pack, "Docker" in the Plugins tab, `packs/docker`; `weep.packs.disabled` takes it out whole |
| `dockerfile` | language row id, grammar name | `Dockerfile`, `Containerfile`, `Dockerfile.*`, `*.dockerfile` (VS Code's id) |
| `dockercompose` | language row id | `compose.yaml`, `docker-compose.yml` and their overrides by name (VS Code's id); no other `.yaml` |
| `dockerfile-language-server` | server row id | `docker-langserver --stdio`, optional |
| `weep.dockerfile.*` | settings prefix | The server's own `docker.languageserver` section |
| `docker/` | folder in WEEP's cache | The id of the container a `docker-run` row started, one file a run, gone with it |
| `weep/docker`, `weep/layers` | icon names | WEEP's own drawings: the tool and a container, an image |
| `WEEP_TEST_DOCKER`, `WEEP_TEST_BUSYBOX` | environment variables | Let `weep-docker`'s live tests use the daemon; the static busybox their image is made of |

`http-responses/` in WEEP's cache also holds the tool's inspections (`<name> inspect.json`), gone
with their tabs.

## The Java and Kotlin pack (`docs/java.md`)

Rungs 0 and 1 add no action. Fleet's `java.runtimes`, `gradle.*`, `maven.*`, the action
`choose-jdk` and the run.json types `gradle`, `maven`, `maven-run`, `java-source-run` are Fleet's
and come with the rungs that do what they name (the four types with rung 2's run half). The rows' ids `java`, `kotlin`, `groovy` and
`java-properties` are VS Code's. Names of WEEP's own:

| Id | Kind | What |
|---|---|---|
| `jvm` | bundled pack id | The pack, "Java and Kotlin" in the Plugins tab, `packs/jvm`; `weep.packs.disabled` takes it out whole |
| `kotlinscript` | row id | A `.kts` file ("Kotlin Script", Fleet's name): Kotlin's grammar, no server |
| `java`, `kotlin`, `groovy`, `properties` | grammar names | tree-sitter-java, `crates/tree-sitter-kotlin-ng`, `crates/tree-sitter-groovy`, tree-sitter-properties |
| `constant.enum` | highlight capture name | `weep-syntax`'s capture table: an enum's constant, painted Fleet's `identifier.field.static` (italic, as Fleet paints it in Java and Kotlin) |
| `weep.jdtls.*` | settings prefix | Eclipse JDT LS' own settings by VS Code's names without `java.` (`weep.jdtls.import.gradle.home`, `weep.jdtls.format.enabled`), its section `java`, sent at the start under `initializationOptions.settings` and pushed. The row's defaults keep its imports offline and download no sources; what downloads, the Gradle and the JVMs it runs are read from the user's own settings only (`servers::USER_ONLY`) |
| `weep.jvm.network` | setting, bool, default `false` | Lets the JVM servers (JDT LS, the Kotlin server) and the Gradle daemons they start resolve host names. Read from the user's own settings only (`Server::network_key`). Off: the servers run with `-Djdk.net.hosts.file` naming the null device in `JAVA_TOOL_OPTIONS` |
| `jvm`, `jvm.online` | environment families (`environment = "jvm"`) | `JAVA_TOOL_OPTIONS` with the option above added to the user's own, or with it taken out (`weep_toolchain::jvm`) |
| `network_key` | server row field (pack format) | A key of the user's own settings that, set to true, starts the server under `<environment>.online` in place of its environment |
| `server-state/jdtls`, `server-state/kotlin-lsp` | folders in WEEP's cache | JDT LS' workspace (`-data`) and the Kotlin server's state (`--system-path`), one folder per root |
| `weep/file-java`, `weep/file-kotlin`, `weep/file-groovy` | icon names | WEEP's own outlines: a J, a K, a G with a small y (`crates/weep/assets/icons/weep/`) |

Rung 2's toolchain half (lane `java-jdk`, `docs/java.md` "Rung 2: the JDK") adds no action and
no setting of WEEP's own: it reads Fleet's `java.runtimes` (the kind's list key) and
`java.terminal.addJavaToolchain` (its terminal key), and lays values at JDT LS' own keys
(`java.configuration.runtimes`, `java.import.gradle.java.home`, `java.import.gradle.home`)
where the user's `weep.jdtls.*` set none. Fleet's `choose-jdk` is bound since the join
(below). Names of WEEP's own:

| Id | Kind | What |
|---|---|---|
| `jdk` | toolchain kind id (the rows' `toolchain`, a `toolchains` entry's `kind`) | A Java home (`weep_toolchain::jdk`): on `java`, `kotlin` and `jdtls`; "Java" in the status item, "JDK" its noun |
| `toolchain` | server row field (pack format; not new) | Since rung 2 a server row's kind also gives the server values in its settings where the kind has any (`weep_toolchain::settings_of`, `weep_lsp::servers::toolchain_settings`; the JDK's alone so far) |
| `WEEP_TEST_JDK` | environment variable, for tests | A JDK's home for `weep-toolchain`'s live test (else the `java` on `PATH`'s; skipped without either); since rung 4 also the debuggee's JDK in `weep-lsp`'s `jdt::live` test |

Rung 4 (lane `java-debug`, `docs/java.md` "Rung 4: debug") reads Fleet's
`java.debugger.reloadClassesAfterCompilation` (off unless set) and binds Fleet's
`debug/reload-changed-classes` ("Reload Changed Classes", estimate: IntelliJ's title; no chord),
offered only where a Java file is. Names of WEEP's own:

| Id | Kind | What |
|---|---|---|
| `weep.jvm-attach` | run.json type | An attach by java-debug to a JVM's debug port (`host`, default `localhost`; `port`; `projectName`, JDT LS' project for its sources); Fleet has no JVM attach form. One of the `java` row's `run_types` |
| `java-debug` | adapter name (the `java` row's `adapter`; a server row's `bundles` name) | Microsoft's Java Debug Server inside JDT LS (`weep_dap::JAVA_DEBUG`); its jar the user's VS Code extension's or WEEP's `adapters/java-debug/<version>/` |
| `bundles` | server row field (pack format) | `{ at, names }`: plugins the server loads from files handed in `initializationOptions` at `at` (`weep_lang::Bundles`; JDT LS' `bundles`) |
| `WEEP_TEST_JAVA_DEBUG_JAR` | environment variable, for tests | The java-debug jar for `weep-lsp`'s live test `jdt::live` (with `jdtls` on `PATH`; skipped without) |

Rung 2's run half (lane `java-run`, `docs/java.md` "Rung 2: run") runs Fleet's run.json types
`gradle`, `maven`, `maven-run` and `java-source-run` by Fleet's field names (`tasks`, `args`,
`initScripts`; `mainClass`, `module`; `sourceFile`, `options`) and adds no action and no
setting. Names of WEEP's own:

| Id | Kind | What |
|---|---|---|
| `gradle-init` | folder in WEEP's cache | A `gradle` row's `initScripts`, each written as `<prefix>-<hash>.gradle` and passed as `--init-script` (`weep_run::jvm::init_scripts`) |
| `run-main` | `initScripts` prefix | The init script of a run icon's `gradle` row, which registers the task below |
| `<Class>.main` | Gradle task name | The `JavaExec` task that init script registers in the file's project to run its class on the source set's run time class path (`App.main`, `AppKt.main`), for a `main` the project's `application` does not name |
| `WEEP_TEST_JVM_DEPS` | environment variable, for tests | A folder `weep-run`'s JVM tests may fetch into: Maven's plugins into its `m2` (`-Dmaven.repo.local`), Kotlin's Gradle plugin and standard library into its `gradle` (`GRADLE_USER_HOME`). Without it the Maven and Kotlin tests skip with a message, and nothing is fetched |
| `WEEP_TEST_KOTLIN_PLUGIN` | environment variable, for tests | The Kotlin Gradle plugin's version the Kotlin test asks for (default `2.1.21`) |

Rung 5, the build tools (lane `java-build`, `docs/java.md` "Rung 5: build"), adds no action:
the build tool's tool keeps its `weep/build/*` ids, and a tree row's "Reload project" and
"Download dependencies" are its actions, not keymap actions; so, since the owner's decision 39
(2026-12-22), is "Download the wrapper's Gradle" / "Download the wrapper's Maven" (the row's
action `download-wrapper`, a `command` row running `gradlew --version` or `mvnw --version`
once, offered only while a wrapper's distribution is not downloaded; no setting). Fleet's own read: `maven.home`
(the first of its "Additional maven homes", else one text) and `maven.user.settings` (the first
file, given to `mvn -s`); `gradle.autoImportOnSave` is read since the join (below). Names of
WEEP's own:

| Id | Kind | What |
|---|---|---|
| `gradle`, `maven` | build tool names | Java's and Kotlin's build tools (`weep-gradle`, `weep-maven`), Gradle the rows' `build_tool` and Maven their `more_build_tools`: the build tool's tool ("Gradle", "Projects"; "Maven", "Modules") over the settings and build scripts and `libs.versions.toml`, and over `pom.xml`, read only beside a Java or Kotlin file. A manifest help registered under each name is found by it |
| `more_build_tools` | language row field (pack format) | More build tools beside `build_tool`, each `{ name, manifests }`: a row built by either of two (`weep_lang::Language::build_tools`; a pack claims each once, whichever of its rows name it) |
| `weep.maven.registryLookups` | setting, bool, default `false` | Lets WEEP ask Maven Central (`repo.maven.apache.org/maven2/<group path>/<artifact>/maven-metadata.xml`) for the versions of the coordinates a `pom.xml`, a Gradle build script or `libs.versions.toml` names (decision 8: one key for both build tools). Read from the user's own settings. Never for a file whose build names any repository but Maven Central and Google's (the file, its parents in the workspace and Maven's `settings.xml` mirrors and profile repositories; the build's settings and root scripts but `pluginManagement`), a `SNAPSHOT`, or a coordinate not written out. Its Settings row ("Look up artifacts on Maven Central", beside Go's) shows only where Gradle or Maven is present |
| `maven-central/` in WEEP's cache folder | file location | Earlier Maven Central answers, `maven-central/artifacts/<group>!!<artifact>.json`, used for 30 minutes, by both helps |
| `gradle/weep-init.gradle`, `gradle/tasks-<hash>.tsv` in WEEP's cache folder | file locations | WEEP's Gradle init script (the tasks `weepTasks`, which lists a build's projects and tasks, and `weepResolve`, which resolves its configurations), written on the first click that needs it; a build's listing, read in place of the scripts' plugins while no script is newer |
| `weepTasks`, `weepResolve`, `weepOut` | Gradle task names, a project property | The init script's two tasks (run only when named, by "Reload project" and "Download dependencies") and the file the first writes |
| `WEEP_TEST_MAVEN_REPO` | environment variable, for tests | A local Maven repository holding Maven's default lifecycle plugins, for `weep-maven`'s live test offline (skipped without it, or without `mvn` on `PATH`) |
| `WEEP_MAVEN_ONLINE` | environment variable, for tests | Lets `weep-maven`'s test ask the real Maven Central for `junit:junit` (skipped without) |

Rung 3, the tests (lane `java-test`, `docs/java.md` "Rung 3: tests") adds no action and no
setting: the Tests tool, its rerun and the gutter's icons are the common ones; Fleet's `gradle`
and `maven` types are the run half's and the runners hang on them; since the join the rows the
Tests tool and the gutter make are of those two types. Names of WEEP's own:

| Id | Kind | What |
|---|---|---|
| `gradle-test` | test runner name (a `test_runners` entry of `packs/jvm`) | Gradle's test tasks read live through WEEP's init script (`weep_run::testing::gradle`), on Java's and Kotlin's rows for Fleet's `gradle` type and any `command` row running Gradle with a test task |
| `surefire` | test runner name | Maven's Surefire and Failsafe: the console's class lines and each class's JUnit XML report (`weep_run::testing::surefire`), for Fleet's `maven` type and any `command` row running Maven's tests |
| `weep-gradle-tests.gradle` | file in WEEP's cache (`test-reports/`) | WEEP's Gradle init script, passed with `--init-script`; never written into a project. A coverage run writes it into the system's temporary folder |
| `##weep-test` | line prefix | The init script's lines on Gradle's standard output, each a JSON object (`e`: `task`, `suite`, `start`, `out`, `end`, `suite-end`, `task-end`, `coverage`) |
| `weep.jacoco.xml` | JVM system property (`-D`), WEEP's own | Given to a Gradle coverage run: the init script applies Gradle's `jacoco` plugin and writes each project's XML report to the file it names (`<file>.<n>` after the first) |
| `(class failed)` | test row name | A class that failed outside its tests (a `@BeforeAll`, a class not made): its row, rerun as the whole class |
| `All tests in <project>` | offered row name | The test row offered per Gradle project's test set (`All tests in app (integrationTest)` for another set) and per Maven module (by its `artifactId`); `command` rows until the `gradle` and `maven` types are built, written into run.json only on Edit |
| `WEEP_TEST_GRADLE_USER_HOME` | environment variable, for tests | A Gradle user home holding JUnit 5.11.4 and Gradle's JaCoCo; `weep-run`'s Gradle and JaCoCo tests run the real Gradle `--offline` with it and skip with a message without it |
| `WEEP_TEST_MAVEN_REPO` | environment variable, for tests | A Maven local repository holding Surefire 3.2.5's providers, JUnit 5.11.4 and JaCoCo's plugin 0.8.14; `weep-run`'s Maven and JaCoCo tests run the real Maven `-o` with it and skip without it |

The join (`lane/java-int`, `docs/java.md` "The join") binds Fleet's `choose-jdk` (the JDK's
selector whatever file is in front; its title "Select JDK", the words of Fleet's status item;
no chord; offered where a Java or Kotlin file is) and reads Fleet's `gradle.autoImportOnSave`
(switched off, JDT LS' `java.configuration.updateBuildConfiguration` is `disabled`, unless the
user's own `weep.jdtls.configuration.updateBuildConfiguration` says which); Fleet's
`maven.home` and `maven.user.settings` also reach a `maven` and a `maven-run` row's line. No
action and no setting of WEEP's own. Names of WEEP's own:

| Id | Kind | What |
|---|---|---|
| `gradle-daemons/` in WEEP's cache folder | file location | Where the Gradle daemons a guarded JVM server starts are listed (`-Dorg.gradle.daemon.registry.base=<it>` beside the hosts-file option in the `jvm` environment's `JAVA_TOOL_OPTIONS`, quoted as the JVM reads it where the path holds white space or a quote), so that a user's Gradle run never reuses one; Gradle writes it, with the daemons' logs |
| `javac` | Problems source | The findings of a `java <file>.java` step (`java-source-run`): `weep_run::jvm::JAVAC_LINES`, beside the build tools' `gradle` and `maven` |

## Markdown's source in the editor (lane md, `docs/fleet-probe.md`, "Markdown's source: colours and folds")

Fleet's themes have `markup.heading`, `markup.bold`, `markup.italic`, `markup.code.block`,
`link` and `link.always.visible`, which carry most of it; no action and no setting was added.
Fleet's `markdown.code.fence.editor.highlighting` is not read yet (a fence is always coloured
in its language when WEEP has the grammar). Names of WEEP's own:

| Id | Kind | What |
|---|---|---|
| `weep.markup.link.bracket` | theme attribute key (`textAttributes`) | A Markdown link's and image's `(` `)` and an autolink's `<` `>`. A theme may set it; else it paints as the theme's `metadata` (an estimate) |
| `weep.markup.strikethrough` | theme attribute key | `~~struck~~` text in a Markdown file. A theme may set it; else as the theme's `problem.deprecated` (Fleet's `LINE_THROUGH` in the text's colour) |
| `weep.markup.code.span` | theme key (`textAttributes`) | A Markdown code span between its backticks in the editor: where a theme does not name it, `markup.code.block`'s colour on a faint wash of the text's colour, drawn as a rounded box (the owner's request of 2026-12-21, as the JetBrains IDEs wash a code span; Fleet paints none) |
| `weep.proofreading.typo`, `weep.proofreading.grammar`, `weep.proofreading.style` | theme colour keys | The proofreader's and the spellchecker's lines under `weep.editor.corner` `ide` (the owner's request of 2026-12-21): a wave under a typo and a grammar error, bold dots under a style suggestion, a long sentence's under its last word alone, all drawn over a selection. Where a theme names none: the IntelliJ Platform's open-source values (`docs/fleet-probe.md`, "The proofreader's lines"). With `fleet`, Fleet's straight lines as before |
| `markdown_inline` | grammar name | Markdown's inline grammar, a layer of every paragraph and heading of a `.md` file (`weep_syntax::Language::MarkdownInline`); no row names it, its row is `markdown`'s |
| `markdown.heading`, `markdown.mark`, `markdown.info`, `markdown.code`, `markdown.quote`, `markdown.plain`, `markdown.link`, `markdown.title`, `markdown.escape`, `markdown.entity`, `markdown.italic`, `markdown.bold`, `markdown.strike` | highlight capture names | `weep-syntax`'s capture table (`CAPTURES`), written by its Markdown queries (`markdown.rs`) |
| `a+b` (a span's keys joined by `+`) | a highlight span's attribute | Several Fleet keys at once (`markup.bold+markup.italic`, `markup.heading+link`), laid over each other by the theme (`Theme::syntax_mixed`); a key never holds `+` |

## Databases (the pack so far)

Fleet 1.48 has no data source, connection or SQL execution id, key or file
(`docs/roadmap.md`, the databases pack), so all of it is WEEP's own. The keys inside the
files are listed where they are read, `crates/weep-db/src/connections.rs`; a driver's name is
DataGrip's driver id (`sqlite`, `postgresql`, `duckdb`, `mysql.8`, `mariadb`; DataGrip's older
`mysql` and `mysql.base` are read as `mysql.8`), so its data sources can be imported by name.

| Id | Kind | Does |
|---|---|---|
| `.weep/connections.json` | file location | A workspace's database connections, meant for version control: name, driver, the file or the host, options. Never a password. Read from `.fleet/weep.connections.json` (named with `weep.` because Fleet has no such file beside its `run.json`) while `.weep/` has none, never written there |
| `.weep/connections.local.json` | file location | The user's own part of each of those: the user name, how the password is kept, the schemas chosen, what the server said it is. Not meant for version control. Read from `.fleet/weep.connections.local.json` while `.weep/` has none |
| `connections.json`, `connections.local.json` in WEEP's config folder | file location | The same pair for connections of no workspace |
| `weep://connection/<id>` | the keyring's name for a password | Where a connection's password is kept in the system's keyring, by the connection's id; the entry's user name is the account it is for, `user@host:port`, and it counts for that account alone |
| `weep://connection/<id>/ssh` | the keyring's name for an SSH secret | Where the passphrase of an SSH tunnel's key, or its user's password, is kept (2026-12-22, `docs/databases.md`, step 16), by the connection's `savePassword` as its password is; the entry's user name is the tunnel's account, `user@host:port`, with ` key <file>` after it for a key's passphrase, and it counts for that account alone |
| `ssl.mode`, `ssl.ca`, `ssl.cert`, `ssl.key` | keys of a connection's row | Its encryption (step 16): libpq's `sslmode` words, `disable`, `allow`, `prefer`, `require`, `verify-ca`, `verify-full` (MySQL's `DISABLED`, `PREFERRED`, `REQUIRED`, `VERIFY_CA`, `VERIFY_IDENTITY` read as their twins); no `ssl` is `prefer`. The CA, client certificate and key files, relative to the workspace or absolute; no secret. A URL's or the properties' `sslmode`, `sslrootcert`, `sslcert`, `sslkey` (and MySQL's `ssl-mode`, `ssl-ca`, `ssl-cert`, `ssl-key`, Connector/J's `sslMode` and `useSSL`) are read into it, the row's own `ssl` over them |
| `ssh.host`, `ssh.port`, `ssh.user`, `ssh.auth`, `ssh.key`, `ssh.localPort` | keys of a connection's row | Its SSH tunnel (step 16), run by the system's `ssh`: the host (an alias of `~/.ssh/config` too), its port and user, `auth` `agent` (the default: OpenSSH's own configuration and agent), `key` (the file `ssh.key` alone) or `password`, the local port (unset, a free one) |
| `WEEP_ASKPASS`, `WEEP_SSH_SECRET` | environment variables of the `ssh` WEEP runs | `WEEP_ASKPASS=1` makes WEEP's executable, run by `ssh` as its `SSH_ASKPASS`, answer the prompt in its first argument (`weep_db::ssh::askpass_main`) and exit; `WEEP_SSH_SECRET` is the secret it hands over, in that child's environment alone. Not settings |
| `db-history/` in WEEP's config folder | file location | The statements each connection ran from a SQL file (revisit step 11), as JSON lines: `db-history/<the workspace's path, flattened>/<the connection's id or name>.jsonl`, a header line then a run a line (the text, when it was sent, how long it took, rows fetched or changed, done, or the error's code, the SQL file, the connection's name). The newest 1,000 runs of the last 90 days; never a statement a password, a key or a token could be in; never in the workspace, and deleting it loses only the history |
| `db-cache/` in WEEP's config folder | file location | What each connection's database holds, as last read from its catalog: `db-cache/<the workspace's path, flattened>/<the connection's id or name>.json`. Shown before a connect and written after each read; never in the workspace, and deleting it loses nothing |
| `libraries/` in WEEP's config folder | file location | DuckDB's library installed on the user's click: `libraries/duckdb/2.0.1/` (the pinned release archive for the system, unpacked whole, `libduckdb.so`, `libduckdb.dylib` or `duckdb.dll` among its headers). Looked in after the system's library path and WEEP's own folder; never updated |

### The Database tool, the console, the grid and a CSV file as a table (steps 4 to 6)

The tool and every `weep/database/` action show only once the workspace has a `.sql` file, a
database file (`.sqlite`, `.sqlite3`, `.db`, `.duckdb`) or its own connections file; a
connection in WEEP's config folder alone does not make them show. No chord unless one is named.

| Id | Kind | Does |
|---|---|---|
| `weep/database/jump-to-tool` | action | Opens the Database tool (the right panel): connections, schemas, tables and their parts |
| `weep/database/connect` | action | Connects the tool's selected connection (the only one when nothing is selected), reads its catalog |
| `weep/database/disconnect` | action | Closes it |
| `weep/database/refresh` | action | Reads the connection's catalog again, or the selected schema alone |
| `weep/database/cancel` | action | Cancels what the active SQL file's connection is running; else the statement or the read of the tool's selected connection |
| `weep/database/test-connection` | action | Connects on the side and says in a notification what answered, and how fast |
| `weep/database/copy-name` | action | Copies the selected object's name |
| `weep/database/copy-qualified-name` | action | Copies the selected object's name as a statement writes it: quoted, after its schema (and DuckDB's database), a column after its table |
| `weep/database/open-connections` | action | Opens `.weep/connections.json` in the editor (a copy of `.fleet/weep.connections.json` where only that exists); where the workspace has neither it writes one first, a row per database file found (eight at most), or one in-memory SQLite row |
| `weep/database/run` | action, `ctrl-return` (`cmd-return`) in a SQL file's editor | Runs the statement at the caret, or the selection's statements in order up to the first error, on the file's connection. Outside a SQL file the chord stays Fleet's `editor/insert-new-line-below` |
| `weep/database/run-file` | action | Runs every statement of the SQL file, up to the first error |
| `weep/database/explain` | action | "Explain Plan": the plan of the statement at the caret, or of the selected one, in a tab of the Query Output; the statement is not run. In a SQL file's editor menu too |
| `weep/database/explain-analyze` | action | "Explain Plan with Run": the plan with what running it measured. The statement runs in a transaction that is rolled back; refused in words where the database could keep a change, and on SQLite, which has none (`docs/databases.md`, step 18) |
| `weep/database/attach` | action | Chooses the connection the active SQL file runs on (the status bar item's list) |
| `weep/database/commit`, `weep/database/rollback` | actions | End the connection's open transaction |
| `weep/database/toggle-transaction-mode` | action | Manual transactions on or off for the connection, until WEEP quits (the file's `transactions` is the start) |
| `weep/database/output/jump-to-tool` | action | Opens the Query Output tool (the bottom panel): the log and the result tabs. Offered from the first run on |
| `weep/database/history` | action | The active SQL file's connection's query history in the Goto frame, newest first: each run's statement, when, how long and what it gave; the field filters by words. Enter puts the statement into the file at the caret (with a `;`), Ctrl+Enter (Cmd+Return) runs it again on the connection |
| `weep.database.queryHistory` | setting, bool, default `true` | Keeps each statement a SQL file runs in `db-history/` for `weep/database/history`; off, nothing more is kept and what was kept still lists. Not on a Settings page |
| `sqlConnections` in `layout.json` | key | The connection each SQL file runs on, by the file's path in the workspace: `{ "scope": "workspace" or "user", "key": ... }` |
| `weep/grid/copy` | action, `secondary-c` in a grid | Copies the selection: one cell as it is, several as tab-separated rows |
| `weep/grid/select-all`, `weep/grid/select-row`, `weep/grid/select-column` | actions, `secondary-a`, `shift-space`, `ctrl-space` in a grid | Select all, the current row, the current column |
| `weep/grid/sort` | action | Sorts the loaded page by the current column: ascending, descending, off |
| `weep/grid/export-csv` | action | Writes the selection, or the loaded page, as CSV (RFC 4180) to a file named in a prompt; never over an existing file. A file's table (revisit step 13) writes every row of the file unless cells are selected |
| `weep/grid/export` | action | The export formats' menu (the footer's Export button): CSV, TSV, JSON, Markdown, SQL `INSERT` statements (revisit step 13) |
| `weep/grid/export-tsv`, `weep/grid/export-json`, `weep/grid/export-markdown`, `weep/grid/export-sql-inserts` | actions | As `weep/grid/export-csv`, in TSV, JSON (an array of objects by column name), a Markdown table, or one `INSERT` a row into the result's own table (a file's: its name) in the connection's dialect |
| `weep/grid/next-page`, `weep/grid/previous-page`, `weep/grid/first-page`, `weep/grid/last-page` | actions, `alt-pagedown`, `alt-pageup`, `alt-home`, `alt-end` in a grid | The pages of 500 rows |
| `weep/grid/edit-cell` | action, `enter`, `f2` in a grid | Edits the current cell in place (a double click and typing on a cell do too); Enter or Tab keep the value, Escape drops it |
| `weep/grid/set-null`, `weep/grid/set-default` | actions, `secondary-alt-n`, `secondary-alt-d` in a grid | Sets the selection's editable cells to `NULL`, or to their column's default |
| `weep/grid/add-row`, `weep/grid/delete-rows` | actions, `alt-insert`, `secondary-delete` (and `secondary-backspace`) in a grid | Adds a row after the others; marks the selection's rows to be deleted (an added row goes at once) |
| `weep/grid/revert`, `weep/grid/revert-all` | actions, `secondary-alt-z` for the first in a grid | Takes back the selection's pending changes, or all of them |
| `weep/grid/submit` | action, `secondary-enter` in a grid | Runs the pending changes as statements in one transaction: committed with `transactions: auto`, left open with `manual`; any failure takes all back and the changes stay pending |
| `weep/grid/preview` | action | Shows, under the grid, the statements the pending changes become, as they will run |
| `weep/csv/toggle-table` | action | Shows a `.csv`, `.tsv` or `.tab` file as a table in the text's place, and the text again |
| `weep/csv/toggle-header` | action | Whether the file's first record is its header (guessed at first); a spreadsheet's sheet's too |
| `weep/csv/import` | action | Imports the file the Files tree has selected, or the active tab's (CSV, TSV, Parquet, a spreadsheet), into a table: the import form opens beside the file's table (revisit step 13; the tree's menu row "Import into Database Table...") |
| `weep/database/import-data` | action | On the Database tool's selected table or schema: asks for a file in the prompt, then opens the import form aimed at that table, or at a new table of that schema (revisit step 13) |
| `weep/grid/copy-as-markdown` | action | The selection (more than one cell), else the loaded page, to the clipboard as a GFM table; a row under the export menu's formats (step 17, 2026-12-22) |
| `weep/grid/copy-as-sql-inserts` | action | The same as SQL `INSERT` statements, one a row, in the connection's dialect, into the result's own table where it has one (step 17) |

### A SQL file's run and its column-name hints (revisit step 10)

Settings keys, on the Settings page under Tools, "Databases". The DataGrip extension for VS Code
has the same switches under its own names (`datagrip.editor.runWholeDocument`,
`jetbrains.database.sql.hints.*`); WEEP's defaults are its. The hints are drawn only under
`editor.showInlayHints` and only in a SQL file with a connection, from its catalog as WEEP holds
it (nothing connects for them).

| Id | Kind | Does |
|---|---|---|
| `weep.database.runFileOutsideStatement` | setting, bool, default `false` | `weep/database/run` with the caret in no statement (a blank line that is not right under a statement's end, before the first, or past the last) runs every statement of the file up to the first error, as `weep/database/run-file` does |
| `weep.database.hints.insertValues` | setting, bool, default `true` | In `INSERT ... VALUES`, the target column's name before each value: from the column list, or from the table's columns in the catalog where the list is left out |
| `weep.database.hints.insertSelect` | setting, bool, default `true` | In `INSERT ... SELECT`, the target column's name before each select item that is not already called so |
| `weep.database.hints.star` | setting, bool, default `true` | After `*` and `t.*` in a select list, the columns it stands for |
| `weep.database.hints.setOperations` | setting, bool, default `true` | In a `UNION`, `INTERSECT` or `EXCEPT`, the first query's column names before the later queries' items |
| `weep.database.hints.innerJoin` | setting, bool, default `true` | Before the joined table of an inner `JOIN` (`JOIN`, `INNER JOIN`) whose condition equates the joined table's columns with one earlier table's: how many rows of that table a joined row meets and the other way round (`1 ↔ 0..n`: `1`, `0..1`, `0..n`), from their keys, foreign keys and `NOT NULL`s (2026-12-22) |
| `weep.database.hints.leftJoin` | setting, bool, default `true` | Before the joined table of a `LEFT [OUTER] JOIN` whose condition equates the joined table's columns with one earlier table's: how many rows of that table a joined row meets and the other way round (`1 ↔ 0..n`: `1`, `0..1`, `0..n`), from their keys, foreign keys and `NOT NULL`s (2026-12-22) |
| `weep.database.hints.rightJoin` | setting, bool, default `true` | Before the joined table of a `RIGHT [OUTER] JOIN` whose condition equates the joined table's columns with one earlier table's: how many rows of that table a joined row meets and the other way round (`1 ↔ 0..n`: `1`, `0..1`, `0..n`), from their keys, foreign keys and `NOT NULL`s (2026-12-22) |
| `weep.database.hints.fullJoin` | setting, bool, default `true` | Before the joined table of a `FULL [OUTER] JOIN` whose condition equates the joined table's columns with one earlier table's: how many rows of that table a joined row meets and the other way round (`1 ↔ 0..n`: `1`, `0..1`, `0..n`), from their keys, foreign keys and `NOT NULL`s (2026-12-22) |

### Open DDL and Reveal (the revisit's step 9)

| Id | Kind | Does |
|---|---|---|
| `weep/database/open-ddl` | action | Reads the Database tool's selected table, view, index, trigger, routine or sequence's definition from the database (connecting first where the connection is closed) and opens it as a read-only SQL file on that connection. Menu row "Show SQL Definition" |
| `weep/database/reveal` | action | Selects in the Database tool the table, view, column, routine or schema named at the active SQL file's caret, unfolding the rows above it; reads only the catalog already known, never connects; says in a notification where the name is unknown. Row "Select in Database Tool" in a SQL file's editor menu while the file has a connection |
| `db-cache/<the workspace's path, flattened>/<the connection's id or name>.ddl/` in WEEP's config folder | file location | Where Open DDL writes a definition, one read-only file per object (`<schema>.<name>.sql`, with DuckDB's database and an index's or trigger's table in the name), written again at each Open DDL |

### The MCP server for agents (step 14)

`docs/databases.md`, "Step 14". Off until the user turns it on; read from the user's own
settings only (a workspace's `.weep/settings.json` cannot turn it on or loosen a permission).

| Id | Kind | Does |
|---|---|---|
| `weep.database.mcp.enabled` | setting, bool, default `false` | Starts WEEP's MCP server for agents: Streamable HTTP on 127.0.0.1, a port the system picks and a bearer token made at the start, one server a WEEP process. Off, it is stopped |
| `weep.database.mcp.permissions.readSchema` | setting, `"ask"`, `"allow"` or `"deny"`, default `"ask"` | Whether an agent may read what a database holds (schemas, objects, a description, a test of the connection) |
| `weep.database.mcp.permissions.writeSchema` | setting, as above | Whether an agent's SQL may change the schema: `CREATE`, `ALTER`, `DROP`, `TRUNCATE`, `GRANT`, and any statement WEEP does not know |
| `weep.database.mcp.permissions.readData` | setting, as above | Whether an agent may read rows: `SELECT`, `SHOW`, `EXPLAIN`, a table's preview |
| `weep.database.mcp.permissions.writeData` | setting, as above | Whether an agent's SQL may change rows: `INSERT`, `UPDATE`, `DELETE`, `MERGE`, `COPY`, `CALL`, and the transaction statements |
| `weep/database/mcp/write-config` | action, no chord | Writes the workspace's `.mcp.json` with the server's entry, everything else in the file kept: the entry names the two variables below, never their values |
| `WEEP_MCP_URL`, `WEEP_MCP_TOKEN` | environment variables of WEEP's own terminals | The server's address for the terminal's workspace (`http://127.0.0.1:<port>/mcp/<key>`, the key random a workspace) and its token, in every terminal a workspace opens while the server runs |
| `weep-database` in `.mcp.json` | the server's name in a client's file | `{"type": "http", "url": "${WEEP_MCP_URL}", "headers": {"Authorization": "Bearer ${WEEP_MCP_TOKEN}"}}` |
| `list_connections`, `test_connection`, `create_connection`, `edit_connection`, `list_schemas`, `list_objects`, `describe_object`, `preview_table`, `run_sql`, `fetch_rows`, `cancel`, `export_result` | MCP tools | The server's tools, WEEP's own names and words (`crates/weep-mcp/src/tools.rs`) |

### The connection form, and connections in and out (the revisit's step 12)

The form is an editor tab (`docs/databases.md`, decision 12); its values go to the two connection
files above and its password to the keyring under the name above. Shown with the tool's actions.

| Id | Kind | Does |
|---|---|---|
| `weep/database/new-connection` | action | Opens the connection form for a new connection (also the tool's `+` and its empty state's quick add per driver) |
| `weep/database/edit-connection` | action | Opens the form on the tool's selected connection; one tab per connection |
| `weep/database/rename-connection` | action | Asks for the selected connection's new name and writes it to its file |
| `weep/database/delete-connection` | action | Asks, then takes the selected connection out of its file with the user's part of it; its saved password goes when the files are read again |
| `weep/database/copy-connection` | action, `secondary-c` in the Database tool | Copies the selected row's connection as WEEP's JSON row, without its id and without a password |
| `weep/database/paste-connections` | action, `secondary-v` in the Database tool | Adds the clipboard's connections (WEEP's JSON row, a list of rows, a connections file, or DataGrip's data source XML) to the selected connection's file, the workspace's where none is selected |
| `weep/database/import-datagrip` | action | Adds the data sources of the workspace's `.idea/dataSources.xml` (with `dataSources.local.xml`), or of a project folder chosen where it has none; never a password, and a data source imported before is not added again |


## C and C++ (`docs/c-cpp.md`)

Fleet 1.48 knows clangd (`lsp.clangd.*`, of which WEEP reads `lsp.clangd.arguments` and
`lsp.clangd.compilation.databases`) and a
CMake file icon, and has no run.json type, action or key for CMake, CTest, GoogleTest, Catch2 or
clangd's extensions (`tools/fleet-probe/out/`: `documentation.yaml.md`'s run configurations,
`actions.txt`, `settings.txt`, searched for `cmake`, `ctest`, `gtest`, `catch`, `clang`,
`header`, `switch`). No probe of CLion was made, so nothing of it is taken: the forms below are
WEEP's own. `lsp.clangd.compilation.databases` is "List of paths to compile_commands.json files
that should be used to configure clangd" in Fleet's documentation, which does not say what a
relative path is against: WEEP takes the workspace folder (`weep_cmake::databases`). Fleet hands the list to its own clangd; the common clangd takes one
folder, so WEEP joins several files into one in its cache.

| Id | Kind | Does |
|---|---|---|
| `weep.cmake` | run.json type | A CMake target: `target`, or `file` (a source file; its target is the executable that compiles it, known once the build folder is configured); `action`: `run` (the default: build the target, then run its executable), `build` (the target, or everything without one), `configure`; `project` (the top source folder, absolute or against the workspace; by default the top folder above `file`, else the workspace), `preset`, `buildPreset` (CMake's presets), `config` (a multi-configuration generator's, `Debug` by default), `args` (the program's arguments, Fleet's `command` field), and Fleet's common `workingDir`, `environment`, `environmentFile`, `dependsOn`, `allowParallelRun`. Debugged by lldb-dap: built, then its executable launched (`weep_run::cmake::debug_build`). Fleet has no CMake type |
| `weep.ctest` | run.json type | CTest in the project's build folder after a build of everything: `project`, `preset`, `buildPreset`, `config`, `args` (CTest's own, `["-R", "^unit$"]`). Its tests fill the Tests tool |
| `--weep-cmake` | WEEP's command-line flag | WEEP as the launcher a `weep.cmake` or `weep.ctest` row starts (`weep_cmake::launcher`, called first thing in `main`): `<weep> --weep-cmake <configure\|build\|run\|artifact\|ctest\|ctest-list> --source <dir> --build <dir> [--preset <p>] [--build-preset <p>] [--config <c>] [--generator <g>] [--target <t> \| --file <f>] [--coverage-of <dir>] [--markers] [-- <args>]`. It writes the file API query, configures where the folder has no reply, builds, then runs the executable (or CTest) in its place, or, for `artifact`, prints it as cargo's `compiler-artifact` message for the debugger. `ctest-list` builds nothing and prints `ctest --show-only=json-v1` with a `weep` member (`name`, `file`, `line`) in each test that runs one GoogleTest test, from that program's own listing (`weep_cmake::discovered`). `--coverage-of` names the user's build folder that `--build`, an instrumented one, stands beside. A run tab shows the CMake commands it stands for, not this line |
| `##weep-cmake: built` | a line on a launcher's standard output | With `--markers` (the Tests tool's runs): the build is over and the program starts. A run without it failed to configure or build |
| `.cmake/api/v1/query/client-weep/query.json` in a build folder | file location | CMake's file API query of WEEP's own (the code model and the cache), written by the launcher before it configures; a client's own folder, so another IDE's queries are untouched |
| `build`, `build-weep` | folder names | WEEP's own build folder beside the top `CMakeLists.txt` where no preset names one and none is configured for the project (`weep_cmake::folder`): `build`, or `build-weep` where a `build` folder holds something that is no CMake build |
| `<build folder>-weep-coverage` | folder name | The instrumented build of a coverage run beside the user's build folder (`weep_cmake::cover`), with a `.gitignore` of `*` and WEEP's files in `weep-coverage/` in it; never taken for the project's build folder |
| `compile-commands/<hash>/compile_commands.json` in WEEP's cache folder | file location | Several files of `lsp.clangd.compilation.databases` joined into the one clangd takes, a folder for each clangd's root (`weep_cmake::databases::merge`) |
| `--compile-commands-dir=<folder>` | an argument WEEP gives clangd | Where a CMake project's build folder holds a `compile_commands.json` clangd would not find by itself (a preset's `out/...`), unless the user's `lsp.clangd.arguments` or `lsp.clangd.compilation.databases` names one (`pack::server_arguments`) |
| `weep/switch-source-header` | action, no chord | The header of the source file in the editor, or the source of the header, from clangd's `textDocument/switchSourceHeader`; offered where a language present has clangd (`pack::SERVER_ACTIONS`). Fleet has no id for it (its `switch-to-next-file` is the tabs') |
| `compiler::`, `cmake::` | the Problems tool's sources | Who reports a CMake build's problem: a compiler (its flag or MSVC code after the `::`, `compiler::-Wunused-variable`, `compiler::C4101`) or CMake itself (`weep_cmake::messages::SOURCES`) |
| `test-reports/` in WEEP's cache folder | file location | GoogleTest's JSON reports and CTest's JUnit files of the Tests tool's runs, each removed once read (`weep_run::testing::cc`) |
| `WEEP_CMAKE_LAUNCHER` | environment variable | The launcher a row's command starts instead of WEEP itself: `weep-cmake`'s own `weep-cmake-launcher` binary, for tests and probes |

## The common tools (M12)

Built once, with no language's name in them (`docs/roadmap.md`, M12). `weep/goto/git`,
`weep/type-hierarchy` and Fleet's `go-to-sub` and `go-to-super` are in the tables above, beside
the ids they stand next to.

| Id | Kind | Does |
|---|---|---|
| `buildChoicesByTool` | key in a `layout.json` entry | The build tools' choices, one value per build tool by its id (`{"cargo": ..., "npm": ..., "pyproject": ...}`), each written by its tool's first project (2026-12-22). The single `buildChoices` an older WEEP wrote is kept as it was and read by a build tool with no value of its own, so nobody's saved choices are lost; each build tool takes from it only what it can read |
| `exceptionBreakpoints[].adapter` | key in a `layout.json` entry | The adapter that offered an exception filter (`debugpy`, `js-debug`, `lldb-dap`, `netcoredbg`): each adapter's filter is its own, so one id two adapters offer (`uncaught`, on by default in debugpy and off in js-debug; `all`, js-debug's and netcoredbg's) keeps a state each (2026-12-22). An entry without it (an older WEEP's, and the Rust panic's) stands for every adapter's filter of its id until that adapter first offers it, which then takes its state |

### Symbols (Fleet's tool: `jump-to-symbols-tree-tool`, `new-symbols-tree-tool`)

| Id | Kind | Does |
|---|---|---|
| `weep/symbols-tree/sort-alphabetically` | action | Shows the Symbols tool's siblings by name, or back in source order (off at first, as the IDEs' Structure "Sort Alphabetically"). Fleet's tool has no sorting |
| `weep/symbols-tree/follow-caret` | action | Whether the Symbols tool selects the node under the caret as it moves (on at first, as Fleet's tool does; the IDEs' "Always Select Opened Element", off there) |

### Problems

| Id | Kind | Does |
|---|---|---|
| `weep/problems/jump-to-tool` | action | Shows the Problems tool (the bottom panel): every problem the running servers, the open files' checks and the last build report in the workspace, by file. Fleet has the per-file problems widget alone (`editor/go-to-next-problem`, `editor/close-problems-view`) and no id for a workspace list |


### TODO

Fleet 1.48 has no TODO tool, action or setting (`tools/fleet-probe/out/`: none of
`actions.txt`, `settings.txt`, `documentation.yaml.md` names one; its theme has the
`comment.todo` text attribute, which WEEP paints), so these are WEEP's own.

| Id | Kind | Does |
|---|---|---|
| `weep/todo/jump-to-tool` | action, no chord | Shows the TODO tool (the bottom panel): every TODO and FIXME in the comments of the workspace's files |
| `weep/todo/refresh` | action, no chord | Shows it and scans the workspace again (its refresh button) |
| `weep.todo.patterns` | setting, a list of regexes, default `["\\btodo\\b.*", "\\bfixme\\b.*"]` (both IDEs' defaults) | What the TODO tool lists and the editor paints with `comment.todo`; each matched without regard to case unless it says `(?-i)`, within comments only. An empty list finds nothing. The IDEs keep theirs in a settings page (Editor > TODO); Fleet has no key |


### Recent locations

Fleet 1.48 has no recent-locations list, id or key (its inventory has `goto/recent-file` and
`back`/`forward` only), so these are WEEP's own. No language, no server.

| Id | Kind | Does |
|---|---|---|
| `weep/recent-locations` | action, no chord in Fleet's keymap; `ctrl-shift-e` (`cmd-shift-e`) in the `intellij` preset (`intellij-weep.json`), where that preset moves Fleet's `editor/go-to-previous-problem` to `shift-f2` | The places the caret has recently been, newest first, as a titled list in the Goto frame: each a row (the file, its folder, the enclosing symbol, how long ago) over its five lines of code, the preview under the list. With the list open, the action again switches between all places and the changed ones. The IDEs' Recent Locations |
| `weep/recent-changed-locations` | action, no chord | The same list showing only the places where the text was changed (the IDEs' "edited only") |
| `recentLocations` in `layout.json` | key | The workspace's places, newest first: `{ "path": relative to the root, "line": 0-based, "changed": bool, "at": seconds since the epoch }`, at most 25, written with the layout |


### Bookmarks

Fleet 1.48 has no bookmarks (no action id, key or icon in its inventory), so these are
WEEP's own. No chord in Fleet's keymap (its F11 and Shift+F11 step into and out); the
`intellij` preset gives IntelliJ's defaults where Fleet's `intellij.json` leaves them free
(`intellij-weep.json`, "Chords" at the top; that preset moves step into and out to F7 and
Shift+F8, so F11 and Shift+F11 are the bookmarks' alone).

| Id | Kind | Does |
|---|---|---|
| `weep/toggle-bookmark` | action, `f11` (macOS `f3`) in the `intellij` preset | Adds a bookmark on each caret's line, or removes the one there |
| `weep/next-bookmark`, `weep/previous-bookmark` | actions, no chord (as in IntelliJ) | The next or previous bookmark from the caret, in line order within the file, wrapping (both IDEs, the live pass) |
| `weep/bookmarks/jump-to-tool` | action, `shift-f11` (macOS `cmd-f3`) in the `intellij` preset | Shows the Bookmarks tool (the left panel) |
| `weep/bookmarks/toggle-1` … `toggle-9`, `toggle-0` | actions, one per digit; `ctrl-shift-<digit>` where Fleet's keymap leaves it free: 1 to 6, 8 and 9 on Linux and Windows (Ctrl+Shift+7 is `comment-line`, Ctrl+Shift+0 `zoom-in`), 3 to 9 and 0 on macOS (Ctrl+Shift+1 and 2 are the splits' focus); the rest unbound, listed in the Keymap tab | The primary caret's line's bookmark takes the digit as its mnemonic, a bookmark made when the line has none. A mnemonic is unique in the workspace: taken from another line it moves, the bookmark it was on going; on the line that has it the bookmark goes (the IDEs' Ctrl+Shift+digit) |
| `weep/bookmarks/goto-1` … `goto-9`, `goto-0` | actions, one per digit; `ctrl-<digit>` where free: 1 to 8 on Linux and Windows (Ctrl+0 is `reset-zoom`, Ctrl+9 `debug/toggle-breakpoint`), every digit on macOS; Ctrl+9 too in the `intellij` preset, which moves the breakpoint's toggle. Not in a focused terminal: Ctrl+2 to Ctrl+8, which a terminal encodes (NUL to DEL), go to its program, unless the user's own `keymap.json` binds them | Goes to the workspace's bookmark with that digit, in whichever file (the IDEs' Ctrl+digit); with another open workspace inside this one, to this one's own first, else to the nested one's |
| `weep/bookmarks/toggle-with-mnemonic` | action, `ctrl-f11` (macOS `alt-f3`) in the `intellij` preset | The mnemonic chooser for the caret's line, in the Goto frame: a row per mnemonic (1 to 9, 0, A to Z) saying where it is taken; typing the character or Enter on its row gives it to the line. Also the gutter's right-click menu's "Add Mnemonic Bookmark..." |
| `weep/bookmarks/new-list` | action, no chord | Shows the Bookmarks tool with a field for a new list's name |
| `bookmarks` in `layout.json` | key | A workspace's bookmarks. A row: `{ "path": relative, "line": 0-based, "description"?: text, "mnemonic"?: "1", "list"?: name }` (and `"invalid": true` with the line's old `"text"` for one whose line was deleted). With the first list alone the value is the array of rows, the form since M12, which is still read; with more lists, or the first one renamed, `{ "lists": [{ "name": text, "default"?: true }], "marks": [rows] }`, a row without `"list"` lying in the first. Where one workspace is inside another, each entry holds the lists of its own, and a mnemonic belongs to the innermost open workspace over the file: an entry says each mnemonic once, the workspace's own bookmark's before a nested workspace's (whose own entry has it) |

### The code author

| Id | Kind | Does |
|---|---|---|
| `weep.editor.showCodeAuthor` | setting, bool, default `false` | The author of most of a declaration's lines, from git's blame, as a code vision entry over it (`Ada Quill +1`; `code_author.rs`). Fleet 1.48 has only `editor.showCodeVision` and names no author in its rows, so the key is WEEP's own and off by default; it shows only while `editor.showCodeVision` is on too. A click on the entry is Fleet's `git/toggle-blame` |

### A terminal's program (M13)

Fleet's inventory has no id for a program's status or for a question before a terminal closes
(`actions.txt`, `settings.txt`). Getting a closed terminal back is Fleet's own
`tabs/reopen-closed-tab`, which in Fleet opens files only. The protocol is OSC 7501
(`weep_terminal::status`); no language, no server.

| Id | Kind | Does |
|---|---|---|
| `weep.terminal.programStatus` | setting, bool, default `true` | A terminal's tab shows what its program reports (OSC 7501, or OSC 9;4's progress): working, waiting for the user, failed, done; its words are in the tab's tooltip. Off, nothing is shown and nothing notified; the question before closing still goes by it |
| `weep.terminal.statusNotifications` | setting, bool, default `false` (the owner, 2026-12-23) | A system notification when a terminal's program waits, fails or is done while no WEEP window is active; a click brings that terminal forward. macOS: only from the app bundle |
| `weep.terminal.confirmClose` | setting, `"never"`, `"automatic"` or `"always"`, default `"automatic"` | Whether closing a terminal, its window or WEEP asks first. `automatic`: while something runs in it (its program's own report, else anything but a shell in the foreground) |
| `weep.terminal.undoCloseSeconds` | setting, number 0 to 600, default `60` (the owner, 2026-12-23) | How long a closed terminal's shell runs on, unseen, for `tabs/reopen-closed-tab` to bring back as it was; after that, or with 0, reopening starts a new shell in the same folder |

### The frame rate counter

Fleet 1.48 has no frame rate or performance overlay: no action id or settings key for one
in its inventory (`actions.txt` has only `debug/drop-frame` for "frame", `settings.txt`
nothing for "fps", "frame" or "perf"), so these are WEEP's own. No language, no server.

| Id | Kind | Does |
|---|---|---|
| `weep.showFrameRate` | setting, bool, default `true` (while WEEP is in alpha: the owner, 2026-12-08; it was `false`) | A counter in the window's corner (`frame_meter.rs`; over the status bar's right end, in the `tui` skin two rows of cells there): a graph over `fps  60  frame    4.2 ms  max    9.8 ms`. It counts the frames the window painted, and while it shows asks for the next frame in every frame (gpui paints only when something changed, and a still window read its caret's 2 fps), so the whole window is drawn again at the display's rate and `fps`, the frames finished in the second before the one showing it, is the display's rate when WEEP keeps up, still or busy; that costs a core's work while it is on. `frame` is the last frame's time, from the start of the window's render until gpui has presented it; `max` the longest such time in the second that ended with the last frame. The graph is `fps` taken four times a second over the last half minute, the newest at the right (in the `tui` skin a block character a sample, as many as fit): each bar as tall as its share of the best rate seen in the window, which stands for the display's, and green from 90 % of it (`gitAdded`'s text colour), yellow from 50 % (`problem.warning`), red under that (`problem.error`); the `fps` number has the newest bar's colour. A time with no frame at all (a stall, but a hidden window too) is filled with the rate read after it, so it shows as a red dip. Work before a frame starts (an event handler on the main thread) is in no frame's time and shows as a low `fps` beside short frames. Off, it costs one settings lookup a frame. On the Settings page's General group ("Show the frame rate"). The probe drivers start WEEP with it off |
| `weep.window.customTitleBar` | setting, bool, default `true` | Linux: WEEP asks the compositor for client-side decorations and, where it gets them, the toolbar is the window's caption (Fleet's three round buttons, the empty part moving the window, a resize band along the edges, a hairline round the window, on Wayland rounded corners; `window_frame.rs`, `toolbar::Caption`). Off, or where the compositor insists, the system's title bar; on GNOME, whose compositor draws no title bar for a Wayland window, the caption stays WEEP's with the setting off too. On X11 it is WEEP's only under a window manager that lists `_GTK_FRAME_EXTENTS` (xfwm4 does, openbox does not). Read live: open windows change too. Nothing on Windows and macOS, whose captions are Fleet's |
| `weep/toggle-frame-rate` | action, no chord | "Toggle Frame Rate Counter" in Goto's Actions: flips the key in WEEP's settings file |

### Smooth scrolling

The switch and the multiplier are Fleet's keys (`smoothScrolling`, "Enables animated transition
of scroll on mouse wheel events", and `scrollSensitivity`, "A multiplier to be used on the deltaX
and deltaY of mouse wheel scroll events": both in Fleet's `documentation.yaml`), so they are not
listed here. Fleet has no key for the animation's time, so that one is WEEP's own. No language,
no IDE probe.

| Id | Kind | Does |
|---|---|---|
| `weep.smoothScrolling.duration` | setting, number, default `150` | The milliseconds in which a wheel notch's glide covers 99 % of its way under `smoothScrolling` (`smooth_scroll.rs`: a critically damped spring, so notches turned quickly run into one motion; kept within 20 to 1000). Read at every notch and frame, so a change in the settings file holds at once. On the Settings page's Application, Appearance group ("Smooth scrolling time, ms", under "Smooth scrolling") |

### Zoom by the wheel

Fleet 1.48 zooms only the whole window, by `zoomLevel` and its `zoom-in`, `zoom-out` and
`reset-zoom` actions, with no wheel for them and no zoom of one split or terminal (nothing in
`actions.txt` or `documentation.yaml` for either), so these are WEEP's own. No language, no IDE
probe.

| Id | Kind | Does |
|---|---|---|
| `weep.mouseWheelZoom` | setting, bool, default `true` (the owner's ask, 2026-12-10) | Ctrl with the wheel (Cmd on macOS) over a split showing an editor zooms that split's editors' text (the font and its line; the gutter's icons, the tab row and the rest keep their size), over a terminal that terminal's text: 50 % to 800 % in steps of 10 %, a notch a step, a touchpad's scroll a step every 40 px. With Alt (Option) too it is `zoomLevel`, the whole window, from 70 % to 300 % (Fleet documents 2.0 as `zoomLevel`'s top; WEEP's reaches 3.0, for the keyboard's `zoom-*` and `--zoom` too, the owner's ask, 2026-12-10) and written to the settings file as the `zoom-*` actions write it. Over anything else Ctrl with the wheel scrolls as it would without. Each change shows the indicator in the window's centre for 1.5 s, longer while the pointer is on it: what changed ("Editor", "Terminal", "Window"), its percentage between minus and plus, and "Reset all", which puts the window's zoom and every split's and terminal's in every window back to 100 % (`zoom.rs`). A new split starts at the zoom of the one it splits. None in the tui skin. On the Settings page's Application, Appearance group ("Zoom with Ctrl+mouse wheel") |
| `editorZoom` in `layout.json` | key | The zoom of the text of the split that was active, left out at 100 %: splits are not kept, so the split a workspace opens with takes it. A terminal's zoom is not kept |

### The spellchecker and autocorrect

Fleet 1.48's spellchecker is its bundled Spellchecker plugin, on Fleet's own keys
(`spellchecker.daemon.enable`, off by default; `spellchecker.dictionaries.hunspell`) and with no
action id (Actions finds nothing for "spell", "dictionary" or "typo"; `docs/fleet-probe.md`, "The
spellchecker"). Fleet has no autocorrect, so its two keys are WEEP's own, at the owner's ask
(Windows Notepad's autocorrect). No language, no IDE probe.

| Id | Kind | Does |
|---|---|---|
| `weep.autocorrect.enabled` | setting, bool, default `true` | While the spellchecker is on (`spellchecker.daemon.enable`), in a plain text or Markdown file (in Markdown only in its text) with one caret, a word of the list typed and ended by a space or closing punctuation (`. , ; : ! ? ) ] } "`) is replaced by its correction, keeping its case (`teh` → `the`, `Teh` → `The`, `TEH` → `THE`; a lone `i` → `I`). The replacement is an undo step of its own after the typing's. A word in the project dictionary is never corrected, nor one in a run with a URL or code character. The list is WEEP's own, 150 common misspellings, each outside the bundled dictionary and its correction inside it (tested, `weep_spell::autocorrect::BUILTIN`). On the Settings page's Editor, Spelling group |
| `weep.autocorrect.replacements` | setting, object, default `{}` | A person's own pairs, `{"teh": "the"}`, over WEEP's list; an empty value takes one of WEEP's pairs away. The Settings page links to it in the file |
| `.weep/project-dictionary.txt` outside a workspace | file | The project dictionary (`.weep/`'s, read over Fleet's `.fleet/project-dictionary.txt`) is the workspace's; a file in no workspace adds its words to `project-dictionary.txt` in WEEP's config folder |

### A Markdown table (from a live probe of RustRover, 2026-12-21)

Fleet 1.48 has no table action or setting (its `markdown/*` ids are the five styling edits;
Fleet's inventory has nothing for "table"). RustRover 2026.3's behaviour was probed live
(`rust-rover-probe/reports/live-mdtable.md`); the ids, words and icons are WEEP's. The edits are
`weep_markdown::table`, tested; the editor side `editor/md_table.rs`. The actions are offered in
Goto only where a Markdown file is (`pack::LANGUAGE_ACTIONS`), act in a focused Markdown editor
on the caret's column or row (the toolbar's on the clicked one) and pass the key on elsewhere;
they are in the editor menu's Table submenu while the caret is in a cell. No chords.

| Id | Kind | Does |
|---|---|---|
| `weep/markdown/move-column-left`, `weep/markdown/move-column-right` | action | The column's cells swap with the neighbour's in every row, the delimiter's too, each cell's spacing kept |
| `weep/markdown/insert-column-left`, `weep/markdown/insert-column-right` | action | A column of `   ` cells (`---` in the delimiter row) before or after |
| `weep/markdown/delete-column` | action | The column's cells and a pipe each go; not the last column |
| `weep/markdown/align-column-left`, `-center`, `-right` | action | The delimiter cell rewritten as wide as it was: `:--`, `:-:`, `--:` |
| `weep/markdown/select-column` | action | A selection per row over the column's cell, delimiter included |
| `weep/markdown/move-row-up`, `weep/markdown/move-row-down` | action | A body row swaps with its neighbour (the header and delimiter stay) |
| `weep/markdown/insert-row-above`, `weep/markdown/insert-row-below` | action | A blank row, its cells as wide as the row's; below the header means after the delimiter |
| `weep/markdown/delete-row` | action | A body row's line goes |
| `weep/markdown/select-row` | action | The row's cells selected |
| `weep/markdown/format-table` | action | RustRover's "Aligned" table style: each cell padded to its column's widest text in display columns (CJK two), one space from its pipes, by the column's alignment; the delimiter cells all dashes; cells past the header's count and a row's missing closing pipe left as they are; the caret kept in its cell |
| `weep/markdown/insert-table` | action | A table of a header and two rows, three columns, at the caret (`|   |` cells, the caret after the first pipe); RustRover asks the size on a grid, WEEP's action has none |
| `weep/markdown/set-paragraph` | action | The line the selection starts on loses its `#` heading marker (`weep_markdown::set_heading`); for each caret. The selection toolbar's heading menu, Goto and the keymap |
| `weep/markdown/set-heading-1` … `weep/markdown/set-heading-6` | actions | That line made an ATX heading of the level: its `#` marker put or changed, the selection kept on its text |
| `weep/markdown/toggle-bullet-list`, `weep/markdown/toggle-numbered-list`, `weep/markdown/toggle-task-list` | actions | The lines the selection touches made items of a `- `, `1. ` (counted from 1) or `- [ ] ` list, their indent kept, another list's marker changed (a task keeps its box's mark), empty lines among them left; when every one is such an item already, the markers taken off (`weep_markdown::toggle_list`). The lines stay selected |
| `weep.markdown.tableCellNavigation` | setting, bool, default `true` | In a cell, with one caret and no completion popup, snippet session or snippet prefix claiming the key (vim mode: in insert mode only): Tab to the start of the next cell's text (past the delimiter row to the next row; from the last cell to the line's end), Shift+Tab to the end of the previous cell's (in the first cell, nowhere); in the delimiter row the keys are plain |
| `weep.markdown.tableNewRow` | setting, bool, default `true` | Shift+Enter in a cell: a blank row after the caret's (after the delimiter from the header), its cells as wide as the header's, the caret at its end |
| `weep.markdown.tableLineBreak` | setting, bool, default `true` | Enter in a cell (not the delimiter row) puts `<br/>` at the caret |
| `weep.markdown.tableFormatOnType` | setting, bool, default `false` (RustRover's default) | A typed char in a table whose rows all have both pipes formats it (as `format-table`), the spaces typed before the caret kept; one undo step takes back a run of typing with its formatting |
| `weep.markdown.tableAlignVisually` | setting, bool, default `true` | Such a table is drawn with its cells padded so the pipes line up, the text untouched (room drawn as inlay text, `editor/inlay.rs`); not where soft wrap would wrap its rows |
| `weep.markdown.tableHandles` | setting, bool, default `true` | Such a table has a bar over each column on the line above and one left of each row; the pointer lights one, a click opens a floating toolbar of the column's (move left and right, insert left and right, select, align left, centre, right, delete) or row's (move up and down, insert above and below, select, delete) actions, which an action, Escape, an edit or a caret's move closes |
| `weep.markdown.selectionToolbar` | setting, bool, default `true` | A toolbar over a selection in a Markdown file, after the JetBrains IDEs' floating toolbar (the owner's recording of RustRover, 2026-12-21; Fleet 1.48 has none): the line's heading level as a menu (Paragraph, Heading 1 to 6), bold, italic, strikethrough, code and link (Fleet's `markdown/*` actions), then the bullet, numbered and task lists. Over one selection made with the mouse once the button is up, while it is not empty; Escape shuts it for that selection. Above the selection's first row, below its last without room. RustRover's "Add Note for Agent" is left out. Behaviour only: sizes are the table toolbar's, the words and icons WEEP's (`editor/md_select.rs`) |
| `weep.markdown.foldLinks` | setting, bool, default `true` | A Markdown link's or image's address is drawn folded in the editor, `[text](…)`, after the JetBrains IDEs' folded link destinations (the owner's request of 2026-12-21, a shot of RustRover); the behaviour only, the mark is WEEP's own `…` in Fleet's `editor.foldedMark.*` colours. The text is never changed: the address is left out of the drawn line and the rows wrap by what is drawn. A folded address is one place to the carets: a caret moved into it comes out at its far side, in vim's modes too, and a stretched selection takes it whole. It opens on a click on its mark, on `editor/expand-folding` with the caret beside it, when the text is edited with a caret beside it (nothing is typed or deleted unseen) and when a selection is put inside it (a find's match); once open it stays open wherever the caret goes, until `editor/collapse-folding` with the caret in it. Which are open is the view's own and not kept between runs. Never folded: an address over several rows, one of a single char, a reference link, and the links of a table drawn lined up (`weep.markdown.tableAlignVisually`). `editor/link_fold.rs`; both skins |
