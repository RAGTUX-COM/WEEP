//! Binds the keymap: Fleet's chods for the actions WEEP has, read from the
//! bundled `assets/keymap/default.json` (Fleet's own format and defaults),
//! or from a preset the `keymap` setting names (one of Fleet's eight preset
//! files copied to `~/.config/weep/keymaps/<name>.json`), and then from the
//! user's `~/.config/weep/keymap.json` if there is one.
//!
//! The same table serves `goto/action`: every Fleet action id WEEP answers
//! to, with the gpui action it dispatches and the chord to show beside it.
//!
//! Each layer is marked with its `weep_keymap::Source` as it is read, and
//! bound in that order, so a later layer's chord wins over an earlier
//! one's in the same context. The table says which gpui contexts an id is
//! heard in (`contexts_of`, the Keymap tab's When column); an entry's
//! `weep.when` (WEEP's own key) binds it under that predicate instead.

use crate::actions::*;
use gpui::{Action, App, Global, KeyBinding, KeyBindingContextPredicate};
use std::collections::HashMap;
use weep_keymap::{Keymap, Platform};

const EDITOR: Option<&str> = Some("Editor");
const DIFF_TEXT: Option<&str> = Some("DiffText");
const WORKSPACE: Option<&str> = Some("Workspace");
const FILE_EDIT: Option<&str> = Some("Workspace && !Input");
/// Alt+2 is also `toggle-bottom-panel`; the Goto preview toggle applies only while
/// a popup has the focus, as Fleet resolves it by context.
const POPUP: Option<&str> = Some("Popup");
/// A focused terminal's own copy, paste, select-all and clear (M5).
const TERMINAL: Option<&str> = Some("Terminal");
/// M8: the debugger tools' own actions (`debug_tool.rs` sets these contexts):
/// the watches in the Debug tool, the breakpoint list's rows. Fleet's
/// Backspace and Delete for them would delete text anywhere else.
const DEBUG_TOOL: Option<&str> = Some("DebugTool");
const BREAKPOINTS_TOOL: Option<&str> = Some("BreakpointsTool");
const QUERY_HISTORY: Option<&str> = Some("SearchTool || FindQuery");
/// M10: the open quick fixes popup in an editor (`editor/problems.rs`); its
/// Ctrl+P is `goto/file` everywhere else.
const QUICK_FIXES: Option<&str> = Some("QuickFixes");
/// The startup page (`start_page.rs`): `open` there too.
const START_PAGE: Option<&str> = Some("StartPage");
/// The databases pack, step 6: a focused data grid (`data_grid.rs`).
const DATA_GRID: Option<&str> = Some("DataGrid");
/// The Files tree (`file_tree.rs`): its Alt+Left and Alt+Right step through
/// a compact folder's names there, and are `back` and `forward` elsewhere.
const FILE_TREE: Option<&str> = Some("FileTree");
const TREE_EDIT: Option<&str> = Some("FileTree && !Input");
/// The Docker tool's tree (`docker_tool.rs`).
const DOCKER_TOOL: Option<&str> = Some("DockerTool");
/// A list's element (`list.rs`): every tool's rows.
const LIST: Option<&str> = Some(crate::list::CONTEXT);
/// A button, chip or check box that takes the focus (`focus_cycle.rs`).
const STOP: Option<&str> = Some(crate::focus_cycle::STOP);
/// Fleet's confirm dialog (`dialog.rs`).
const DIALOG: Option<&str> = Some(crate::dialog::CONTEXT);
/// The Markdown preview (`markdown_preview.rs`): its own copy and select-all
/// of the text selected with the mouse.
const MARKDOWN_PREVIEW: Option<&str> = Some(crate::markdown_preview::CONTEXT);

/// What a chord of the keymap is bound to: an action and the context it is
/// heard in. The chord itself is a string read at run time, which gpui
/// parses only with the app at hand ([`key_binding`]), so the table hands
/// these out and [`bind`] makes the bindings.
struct Bound {
    action: Box<dyn Action>,
    context: Option<&'static str>,
}

impl Bound {
    fn new(action: impl Action, context: Option<&'static str>) -> Self {
        Self {
            action: Box::new(action),
            context,
        }
    }

    #[cfg(test)]
    fn action(&self) -> &dyn Action {
        &*self.action
    }
}

/// A binding of a chord that is not a literal of the program (a keymap
/// file's) or that names `secondary-`: gpui's `KeyBinding::new` takes only
/// a literal and panics on `secondary-`, which it resolves by the host the
/// app runs on. `None` for a chord gpui's parser refuses.
pub fn key_binding(
    keystrokes: &str,
    action: Box<dyn Action>,
    context: Option<&str>,
    cx: &App,
) -> Option<KeyBinding> {
    let context = match context {
        Some(context) => Some(KeyBindingContextPredicate::parse(context).ok()?.into()),
        None => None,
    };
    KeyBinding::load(keystrokes, action, context, false, None, cx).ok()
}

/// The Fleet ids whose chord the focused component reads its own way (the
/// keyboard probe: Fleet's keymap has no context conditions, so Space is
/// `select` in a list and `toggle` on a check box, Ctrl+Enter
/// `confirm-dialog` in a dialog and `open-in-tab` in a list): bound in the
/// components' contexts beside [`bindings`], so a user's keymap that moves
/// one of these ids moves it everywhere. None of them is a command the
/// Goto panel offers.
fn component_bindings(action: &str) -> Vec<Bound> {
    use crate::focus_cycle as focus;
    use crate::list;
    match action {
        "arrow-up" => vec![Bound::new(list::Up, LIST)],
        "arrow-down" => vec![Bound::new(list::Down, LIST)],
        "arrow-left" => vec![Bound::new(list::Left, LIST)],
        "arrow-right" => vec![Bound::new(list::Right, LIST)],
        "home" => vec![Bound::new(list::Home, LIST)],
        "end" => vec![Bound::new(list::End, LIST)],
        "page-up" => vec![Bound::new(list::PageUp, LIST)],
        "page-down" => vec![Bound::new(list::PageDown, LIST)],
        "confirm" => vec![
            Bound::new(list::Confirm, LIST),
            Bound::new(focus::Press, STOP),
        ],
        "select" => vec![
            Bound::new(list::Select, LIST),
            Bound::new(focus::Press, STOP),
        ],
        "toggle" => vec![
            Bound::new(list::Toggle, LIST),
            Bound::new(focus::Press, STOP),
        ],
        "alternative-confirm" => vec![Bound::new(list::AlternativeConfirm, LIST)],
        "open-in-tab" => vec![
            Bound::new(list::OpenInTab, LIST),
            Bound::new(list::OpenInTab, Some("TextSearchPopup")),
        ],
        "navigate/edit" => vec![Bound::new(list::NavigateEdit, LIST)],
        // A list's own menu, under its row; a list without one passes it on
        // to the workspace's (`show_context_menu`).
        "show-context-menu" => vec![Bound::new(list::ContextMenu, LIST)],
        // Within the focused component only (`focus_cycle.rs`); the
        // editor's, a popup's and a field's own Tab bind deeper and go first.
        "focus-next" => vec![
            Bound::new(focus::FocusNext, WORKSPACE),
            Bound::new(focus::FocusNext, START_PAGE),
        ],
        "focus-prev" => vec![
            Bound::new(focus::FocusPrev, WORKSPACE),
            Bound::new(focus::FocusPrev, START_PAGE),
        ],
        "confirm-dialog" => vec![Bound::new(crate::dialog::ConfirmDialogAction, DIALOG)],
        // The editor's own, on the preview's selected text.
        "copy" => vec![Bound::new(Copy, MARKDOWN_PREVIEW)],
        "select-all" => vec![Bound::new(SelectAll, MARKDOWN_PREVIEW)],
        _ => Vec::new(),
    }
}

/// One table, three readers: the key bindings, the boxed action for an id
/// (menus and the Goto panel dispatch it), and the list of canonical ids
/// (the first spelling of each arm) the Goto panel offers. A row may name
/// more contexts after the first (`EDITOR + BREAKPOINTS_TOOL`): its chords
/// bind in each; the first decides `is_editor_action`.
macro_rules! action_table {
    ($( $first:literal $(| $alias:literal)* => $action:ident, $ctx:ident $(+ $more:ident)* ;)*) => {
        /// What a Fleet action id binds (one per context), empty for one
        /// WEEP lacks.
        fn bindings(action: &str) -> Vec<Bound> {
            match action {
                $( $first $(| $alias)* => vec![
                    Bound::new($action, $ctx)
                    $(, Bound::new($action, $more))*
                ], )*
                _ => Vec::new(),
            }
        }

        /// The action a Fleet id stands for, boxed for `Window::dispatch_action`.
        pub fn action_for(action: &str) -> Option<Box<dyn Action>> {
            match action {
                $( $first $(| $alias)* => Some(Box::new($action)), )*
                _ => None,
            }
        }

        /// Whether the id's action runs in the editor (and so needs one focused).
        pub fn is_editor_action(action: &str) -> bool {
            match action {
                $( $first $(| $alias)* => $ctx == EDITOR, )*
                _ => false,
            }
        }

        /// Every Fleet action id WEEP answers to, one spelling per action.
        pub const ACTION_IDS: &[&str] = &[ $( $first, )* ];

        /// The other spellings of an id of [`ACTION_IDS`] (Fleet's
        /// synonyms, WEEP's old ids), empty for the rest.
        pub fn aliases_of(action: &str) -> &'static [&'static str] {
            match action {
                $( $first => &[ $( $alias ),* ], )*
                _ => &[],
            }
        }
    };
}

action_table! {
    "save-file" => Save, WORKSPACE;
    "save-all" => SaveAll, WORKSPACE;
    "close-tab" | "tabs/close-tab" => CloseTab, WORKSPACE;
    "tabs/close-other-tabs" => CloseOtherTabs, WORKSPACE;
    "tabs/close-tabs-to-the-right" => CloseTabsToTheRight, WORKSPACE;
    "tabs/close-saved-tabs" => CloseSavedTabs, WORKSPACE;
    "tabs/reopen-closed-tab" => ReopenClosedTab, WORKSPACE;
    "close-window" => CloseWindow, WORKSPACE + START_PAGE;
    "goto/go-to-next-tab" | "next-tab" | "tabs/next-tab" => NextTab, WORKSPACE;
    "goto/go-to-previous-tab" | "prev-tab" | "tabs/previous-tab" => PrevTab, WORKSPACE;
    // Ctrl+Tab's "Switch Files" (`switcher.rs`).
    "switch-to-next-file" => SwitchToNextFile, WORKSPACE;
    "switch-to-previous-file" => SwitchToPreviousFile, WORKSPACE;
    "toggle-left-panel" => ToggleLeftPanel, WORKSPACE;
    "toggle-bottom-panel" => ToggleBottomPanel, WORKSPACE;
    "toggle-right-panel" => ToggleRightPanel, WORKSPACE;
    "weep/maximize-editor" => MaximizeEditor, WORKSPACE;
    "hide-all-panels" => HideAllPanels, WORKSPACE;
    "hide-active-panel" => HideActivePanel, WORKSPACE;
    "focus-editor" => FocusEditor, WORKSPACE;
    "new-file" => NewFile, WORKSPACE + START_PAGE;
    "split-right" => SplitRight, WORKSPACE;
    // Fleet's id (in its presets' keymaps, no chord in its own).
    "split-down" => SplitDown, WORKSPACE;
    // WEEP's own: the tab row's menu, at the owner's ask (VS Code's rows).
    "weep/move-tab-into-new-window" => MoveTabIntoNewWindow, WORKSPACE;
    "weep/copy-tab-into-new-window" => CopyTabIntoNewWindow, WORKSPACE;
    // WEEP's own id for Fleet's tree-menu row, which has none.
    "open-in-split" => OpenInSplit, WORKSPACE;
    "git/commit/jump-to-tool" | "git/commit/new-tool" => GitCommitJumpToTool, WORKSPACE;
    "git/file-history" => GitFileHistory, WORKSPACE;
    "git/compare-with-branch" => GitCompareWithBranch, WORKSPACE;
    "git/compare-with-commit" => GitCompareWithCommit, WORKSPACE;
    "git/history/jump-to-tool" | "git/history/new-tool" => GitHistoryJumpToTool, WORKSPACE;
    "git/toggle-blame" => GitToggleBlame, WORKSPACE;
    "git/push" => GitPush, WORKSPACE;
    "git/pull" => GitPull, WORKSPACE;
    "git/new-branch" => GitNewBranch, WORKSPACE;
    "git/branches" => GitBranches, WORKSPACE;
    "git/revert" => GitRevert, WORKSPACE;
    "git/interline-toolbar/show-diff" => GitShowDiff, WORKSPACE;
    "git/fetch" => GitFetch, WORKSPACE;
    "git/pull-and-push" => GitPullAndPush, WORKSPACE;
    "git/init" => GitInit, WORKSPACE;
    "new-diff-tab-tool" => NewDiffTab, WORKSPACE;
    "diff/two-files" => DiffTwoFiles, WORKSPACE;
    "diff/with-clipboard" => DiffWithClipboard, WORKSPACE;
    "unsplit" => Unsplit, WORKSPACE;
    "focus-next-split" => FocusNextSplit, WORKSPACE;
    "focus-previous-split" => FocusPreviousSplit, WORKSPACE;
    "focus-left-split" => FocusLeftSplit, WORKSPACE;
    "focus-right-split" => FocusRightSplit, WORKSPACE;
    "focus-top-split" => FocusTopSplit, WORKSPACE;
    "focus-bottom-split" => FocusBottomSplit, WORKSPACE;
    "focus-first-split" => FocusFirstSplit, WORKSPACE;
    "focus-last-split" => FocusLastSplit, WORKSPACE;
    "move-tab-to-next-split" => MoveTabToNextSplit, WORKSPACE;
    "move-tab-to-previous-split" => MoveTabToPreviousSplit, WORKSPACE;
    "move-tab-to-left-split" => MoveTabToLeftSplit, WORKSPACE;
    "move-tab-to-right-split" => MoveTabToRightSplit, WORKSPACE;
    "move-tab-to-top-split" => MoveTabToTopSplit, WORKSPACE;
    "move-tab-to-bottom-split" => MoveTabToBottomSplit, WORKSPACE;
    "move-tab-to-first-split" => MoveTabToFirstSplit, WORKSPACE;
    "move-tab-to-last-split" => MoveTabToLastSplit, WORKSPACE;
    "zoom-in" => ZoomIn, WORKSPACE;
    "zoom-out" => ZoomOut, WORKSPACE;
    "reset-zoom" => ResetZoom, WORKSPACE;
    "toggle-full-screen" => ToggleFullScreen, WORKSPACE;
    "minimize-window" => MinimizeWindow, WORKSPACE;
    "edit-settings-file" => EditSettingsFile, WORKSPACE;
    "edit-keymap-file" => EditKeymapFile, WORKSPACE;
    "open-settings" => OpenSettings, WORKSPACE;
    "select-keymap" => SelectKeymap, WORKSPACE;
    "open-keymap" => OpenKeymap, WORKSPACE;
    "select-theme" => SelectTheme, WORKSPACE;
    // WEEP's own: the toolbar gear's menu by keys (Fleet's has no id).
    "weep/show-settings-menu" => ShowSettingsMenu, WORKSPACE;
    // WEEP's own: the gear's "Configure Workspace..." (Fleet's row has no id).
    "weep/configure-workspace" => ConfigureWorkspace, WORKSPACE;
    // Fleet's Plugins tab, with the installed packs only (`plugins_view.rs`).
    "open-plugins" => OpenPlugins, WORKSPACE;
    // WEEP's own: a pack from a folder or a `.zip` (Fleet has no id).
    "weep/install-pack" => InstallPack, WORKSPACE;
    "quit" => Quit, WORKSPACE;
    "find" => Find, WORKSPACE + START_PAGE;
    "replace" => Replace, WORKSPACE;
    "replace-one" => ReplaceOne, WORKSPACE;
    "replace-all" => ReplaceAll, WORKSPACE;
    "next-occurrence" => NextOccurrence, WORKSPACE;
    "prev-occurrence" => PrevOccurrence, WORKSPACE;
    "find-in-path" => FindInPath, WORKSPACE;
    "replace-in-path" | "search/replace" => ReplaceInPath, WORKSPACE;
    "search/jump-to-tool" => SearchJumpToTool, WORKSPACE;
    "search/new-tool" => SearchNewTool, WORKSPACE;
    "go-to-prev-history-item" => GoToPrevHistoryItem, QUERY_HISTORY;
    "go-to-next-history-item" => GoToNextHistoryItem, QUERY_HISTORY;
    "files/jump-to-tool" | "files/new-tool" => FilesJumpToTool, WORKSPACE;
    "goto/line" => GotoLine, WORKSPACE;
    "goto/everything" => GotoEverything, WORKSPACE;
    "goto/file" => GotoFile, WORKSPACE;
    "goto/symbol" | "goto/symbol-in-file" => GotoSymbol, WORKSPACE;
    "goto/action" => GotoAction, WORKSPACE;
    "goto/tool" => GotoTool, WORKSPACE;
    "goto/recent-file" => GotoRecentFile, WORKSPACE;
    "show-file-symbols" => ShowFileSymbols, WORKSPACE;
    "toggle-goto-preview" => ToggleGotoPreview, POPUP;
    // The Markdown preview beside a Markdown file's editor, and Fleet's
    // Markdown edits. Their chords are other actions' too (Ctrl+B
    // `go-to-declaration`, Ctrl+I, Ctrl+Shift+U, Ctrl+Shift+S): the bundled
    // keymap lists these after them, so they are tried first, and the
    // workspace passes them on in any other file.
    "toggle-split-preview" => ToggleSplitPreview, WORKSPACE;
    "markdown/toggle-bold" => MarkdownToggleBold, EDITOR;
    "markdown/toggle-italic" => MarkdownToggleItalic, EDITOR;
    "markdown/toggle-strikethrough" => MarkdownToggleStrikethrough, EDITOR;
    "markdown/create-code" => MarkdownCreateCode, EDITOR;
    "markdown/create-link" => MarkdownCreateLink, EDITOR;
    // WEEP's own: a Markdown table's actions (`editor/md_table.rs`).
    "weep/markdown/move-column-left" => MdTableMoveColumnLeft, EDITOR;
    "weep/markdown/move-column-right" => MdTableMoveColumnRight, EDITOR;
    "weep/markdown/insert-column-left" => MdTableInsertColumnLeft, EDITOR;
    "weep/markdown/insert-column-right" => MdTableInsertColumnRight, EDITOR;
    "weep/markdown/select-column" => MdTableSelectColumn, EDITOR;
    "weep/markdown/align-column-left" => MdTableAlignColumnLeft, EDITOR;
    "weep/markdown/align-column-center" => MdTableAlignColumnCenter, EDITOR;
    "weep/markdown/align-column-right" => MdTableAlignColumnRight, EDITOR;
    "weep/markdown/delete-column" => MdTableDeleteColumn, EDITOR;
    "weep/markdown/move-row-up" => MdTableMoveRowUp, EDITOR;
    "weep/markdown/move-row-down" => MdTableMoveRowDown, EDITOR;
    "weep/markdown/insert-row-above" => MdTableInsertRowAbove, EDITOR;
    "weep/markdown/insert-row-below" => MdTableInsertRowBelow, EDITOR;
    "weep/markdown/select-row" => MdTableSelectRow, EDITOR;
    "weep/markdown/delete-row" => MdTableDeleteRow, EDITOR;
    "weep/markdown/format-table" => MdTableFormat, EDITOR;
    "weep/markdown/insert-table" => MdTableInsert, EDITOR;
    // WEEP's own: a line's heading level and the lists (`editor/md_select.rs`).
    "weep/markdown/set-paragraph" => MdSetParagraph, EDITOR;
    "weep/markdown/set-heading-1" => MdSetHeading1, EDITOR;
    "weep/markdown/set-heading-2" => MdSetHeading2, EDITOR;
    "weep/markdown/set-heading-3" => MdSetHeading3, EDITOR;
    "weep/markdown/set-heading-4" => MdSetHeading4, EDITOR;
    "weep/markdown/set-heading-5" => MdSetHeading5, EDITOR;
    "weep/markdown/set-heading-6" => MdSetHeading6, EDITOR;
    "weep/markdown/toggle-bullet-list" => MdToggleBulletList, EDITOR;
    "weep/markdown/toggle-numbered-list" => MdToggleNumberedList, EDITOR;
    "weep/markdown/toggle-task-list" => MdToggleTaskList, EDITOR;
    "files/rename" => RenameFile, FILE_EDIT;
    "files/next-compact-folder" => NextCompactFolder, FILE_TREE;
    "files/previous-compact-folder" => PreviousCompactFolder, FILE_TREE;
    "files/delete" => DeleteFile, FILE_EDIT + TREE_EDIT;
    "files/new-folder" => NewFolder, WORKSPACE;
    "toggle-hidden-files" => ToggleHiddenFiles, WORKSPACE;
    "open-in-associated-application" => OpenInAssociatedApplication, WORKSPACE;
    "files/show-in-file-manager" => ShowInFileManager, WORKSPACE;
    "copy-path" | "files/copy-path" => CopyPath, WORKSPACE;
    "show-context-menu" => ShowContextMenu, WORKSPACE;
    "show-main-menu" => ShowMainMenu, WORKSPACE;
    "show-recent-workspaces" => ShowRecentWorkspaces, WORKSPACE;
    "rename-workspace" => RenameWorkspace, WORKSPACE;
    // Fleet answers both with its file dialog; WEEP with a path prompt.
    "open" | "empty-workspace/initiate-opening-file-or-folder" => OpenPath, WORKSPACE + START_PAGE;
    "notifications/toggle" => ToggleNotifications, WORKSPACE;
    "notifications/clear-all" => ClearNotifications, WORKSPACE;
    "weep/show-smart-mode" => ShowSmartMode, WORKSPACE;
    "weep/show-workspace-menu" => ShowWorkspaceMenu, WORKSPACE;
    "weep/next-tool-tab" => NextToolTab, WORKSPACE;
    "weep/prev-tool-tab" => PrevToolTab, WORKSPACE;
    "weep/close-tool-tab" => CloseToolTab, WORKSPACE;
    "weep/install-desktop-entry" => InstallDesktopEntry, WORKSPACE;
    "weep/uninstall-desktop-entry" => UninstallDesktopEntry, WORKSPACE;
    "run-and-debug" => RunAndDebug, WORKSPACE;
    "run/run-in-context" => RunInContext, WORKSPACE;
    "run/rerun" => Rerun, WORKSPACE;
    "stop-run-configurations" => StopRunConfigurations, WORKSPACE;
    "run/stop" => RunStop, WORKSPACE;
    "run/edit-configurations" => RunEditConfigurations, WORKSPACE;
    "run/delete-configuration" => RunDeleteConfiguration, POPUP;
    "editor/go-to-next-problem" => GoToNextProblem, EDITOR;
    "editor/go-to-previous-problem" => GoToPreviousProblem, EDITOR;
    "terminal/new-tool" => TerminalNewTool, WORKSPACE;
    "terminal/toggle" => TerminalToggle, WORKSPACE;
    "terminal/jump-to-tool" => TerminalJumpToTool, WORKSPACE;
    "terminal/new-with-profile" => TerminalNewWithProfile, WORKSPACE;
    "terminal/select-default-profile" => TerminalSelectDefaultProfile, WORKSPACE;
    "terminal/edit-profiles" => TerminalEditProfiles, WORKSPACE;
    "terminal/clear" => TerminalClear, TERMINAL;
    "terminal/copy" => TerminalCopy, TERMINAL;
    "terminal/paste" => TerminalPaste, TERMINAL;
    "select-all-terminal" => SelectAllTerminal, TERMINAL;
    "local-history/make-snapshot" => MakeSnapshot, WORKSPACE;
    "tabs/close-all-tabs" => CloseAllTabs, WORKSPACE;
    "copy-relative-path" => CopyRelativePath, WORKSPACE;
    // Fleet's Help › About id; `about`, WEEP's id before it, kept so a
    // user's keymap naming it binds.
    "show-about-dialog" | "about" => About, WORKSPACE;
    // The main menu's rows (`main_menu.rs`), Fleet's ids. The app answers
    // them but for `toggle-soft-wrap`, the focused editor's.
    "new-workspace" => NewWorkspace, WORKSPACE;
    "save-file-as" => SaveFileAs, WORKSPACE;
    "unsplit-all" => UnsplitAll, WORKSPACE;
    "toggle-soft-wrap" => ToggleSoftWrap, EDITOR;
    "clear-recents" => ClearRecents, WORKSPACE;
    "maximize-window" => MaximizeWindow, WORKSPACE;
    "help/show-documentation" => HelpShowDocumentation, WORKSPACE;
    "help/report-issue" => HelpReportIssue, WORKSPACE;
    "editor/change-line-endings" => ChangeLineEndings, WORKSPACE;
    "editor/paste-from-history" => PasteFromHistory, WORKSPACE;
    // M7: Smart Mode. Run by the workspace, which owns the language servers,
    // on the focused editor.
    "completion" => Completion, EDITOR;
    "smart-completion" => SmartCompletion, EDITOR;
    "show-parameter-info" => ShowParameterInfo, EDITOR;
    "show-documentation" => ShowDocumentation, EDITOR;
    "go-to-declaration" => GoToDeclaration, EDITOR;
    "go-to-type-declaration" => GoToTypeDeclaration, EDITOR;
    "find-usages" => FindUsages, EDITOR;
    "rename" => RenameSymbol, EDITOR;
    "quick-fixes" => QuickFixes, EDITOR;
    "apply-primary-quick-fix" => ApplyPrimaryQuickFix, EDITOR;
    "show-quick-fixes-preview" => ShowQuickFixesPreview, QUICK_FIXES;
    "reformat-code" => ReformatCode, EDITOR;
    "optimize-imports" => OptimizeImports, EDITOR;
    "back" => Back, WORKSPACE;
    "forward" => Forward, WORKSPACE;
    // M8: the debugger. Sessions, steps and the tools run by the workspace
    // (`workspace/debug.rs`); breakpoints and quick evaluate in the editor;
    // the watches and the breakpoint list in their tools.
    "debug/debug-in-context" => DebugInContext, WORKSPACE;
    "debug/resume" => DebugResume, WORKSPACE;
    "debug/pause" => DebugPause, WORKSPACE;
    "debug/step-over" => DebugStepOver, WORKSPACE;
    "debug/step-into" => DebugStepInto, WORKSPACE;
    "debug/force-step-into" => DebugForceStepInto, WORKSPACE;
    "debug/step-out" => DebugStepOut, WORKSPACE;
    "debug/stop" => DebugStop, WORKSPACE;
    "debug/toggle-breakpoint" => DebugToggleBreakpoint, EDITOR;
    "debug/toggle-enabled-breakpoint" => DebugToggleEnabledBreakpoint, EDITOR + BREAKPOINTS_TOOL;
    "debug/remove-breakpoint" => DebugRemoveBreakpoint, BREAKPOINTS_TOOL;
    "debug/add-watch" => DebugAddWatch, DEBUG_TOOL;
    "debug/edit-watch" => DebugEditWatch, DEBUG_TOOL;
    "debug/delete-watch" => DebugDeleteWatch, DEBUG_TOOL;
    "debug/drop-frame" => DebugDropFrame, DEBUG_TOOL;
    "debug/reload-changed-classes" => DebugReloadChangedClasses, WORKSPACE;
    "debug/quick-evaluate-expression" => DebugQuickEvaluateExpression, EDITOR;
    "debug/jump-to-tool" => DebugJumpToTool, WORKSPACE;
    "debug/new-tool" => DebugNewTool, WORKSPACE;
    "debug/breakpoints/jump-to-tool" => DebugBreakpointsJumpToTool, WORKSPACE;
    "new-breakpoints-tool" => NewBreakpointsTool, WORKSPACE;
    "debug/console/jump-to-tool" => DebugConsoleJumpToTool, WORKSPACE;
    "debug/console/new-tool" => DebugConsoleNewTool, WORKSPACE;
    "debugger/attach-to-process" => DebuggerAttachToProcess, WORKSPACE;
    // The Python pack's console: Fleet's two ids, and WEEP's own send (the
    // editor's selection or statement), interrupt and restart. No chord in
    // the bundled keymap; in the console Ctrl+C interrupts
    // (`repl_tool::bind_keys`).
    "python/console/jump-to-tool" => PythonConsoleJumpToTool, WORKSPACE;
    "python/console/new-tool" => PythonConsoleNewTool, WORKSPACE;
    "weep/python/console/send" => PythonConsoleSend, EDITOR;
    "weep/python/console/interrupt" => PythonConsoleInterrupt, WORKSPACE;
    "weep/python/console/restart" => PythonConsoleRestart, WORKSPACE;
    // The C# and F# pack's rung 6 (`docs/csharp.md`): IL and decompiled
    // C# through ilspycmd, JSON pasted as C# types; WEEP's own (Fleet has
    // none). The test-to-tested jump, any language whose row names its
    // tests (`test_names`). None has a chord: IntelliJ's Go to Test
    // (Ctrl+Shift+T) is Fleet's `tabs/reopen-closed-tab`, which Fleet's
    // `intellij` preset keeps.
    "weep/dotnet/show-il-code" => DotnetShowIlCode, EDITOR;
    "weep/dotnet/show-decompiled-code" => DotnetShowDecompiledCode, EDITOR;
    "weep/dotnet/paste-json-as-classes" => DotnetPasteJsonAsClasses, EDITOR;
    "weep/dotnet/paste-json-as-records" => DotnetPasteJsonAsRecords, EDITOR;
    "weep/goto-test" => GotoTest, EDITOR;
    // The C# and F# pack's F# Interactive (rung 6): WEEP's own ids, the
    // Python console's in F#'s words; no chord in the bundled keymap
    // (Rider's Ctrl+\ is its own); in the console Ctrl+C interrupts.
    "weep/fsharp/interactive/jump-to-tool" => FsharpInteractiveJumpToTool, WORKSPACE;
    "weep/fsharp/interactive/new-tool" => FsharpInteractiveNewTool, WORKSPACE;
    "weep/fsharp/interactive/send" => FsharpInteractiveSend, EDITOR;
    "weep/fsharp/interactive/interrupt" => FsharpInteractiveInterrupt, WORKSPACE;
    "weep/fsharp/interactive/restart" => FsharpInteractiveRestart, WORKSPACE;
    // Docker (`docs/docker.md`): Fleet's three ids.
    "docker/jump-to-tool" => DockerJumpToTool, WORKSPACE;
    "docker/new-tool" => DockerNewTool, WORKSPACE;
    "docker/item-context-menu/delete" => DockerDelete, DOCKER_TOOL;
    // The C# and F# pack's rung 6: the packages' check, EF Core's commands.
    "weep/dotnet/packages/jump-to-tool" => DotnetPackagesJumpToTool, WORKSPACE;
    "weep/dotnet/packages/check" => DotnetPackagesCheck, WORKSPACE;
    "weep/dotnet/ef/migrations-add" => DotnetEfMigrationsAdd, WORKSPACE;
    "weep/dotnet/ef/migrations-list" => DotnetEfMigrationsList, WORKSPACE;
    "weep/dotnet/ef/migrations-remove" => DotnetEfMigrationsRemove, WORKSPACE;
    "weep/dotnet/ef/migrations-script" => DotnetEfMigrationsScript, WORKSPACE;
    "weep/dotnet/ef/database-update" => DotnetEfDatabaseUpdate, WORKSPACE;
    "weep/dotnet/ef/database-drop" => DotnetEfDatabaseDrop, WORKSPACE;
    "weep/dotnet/ef/dbcontext-list" => DotnetEfDbContextList, WORKSPACE;
    "weep/dotnet/ef/dbcontext-info" => DotnetEfDbContextInfo, WORKSPACE;
    // M9: the Rust tools (`docs/weep-ids.md`). Fleet's
    // id where it has one (`run/test/show-comparison-failure`), else WEEP's
    // own under `weep/`, which no Fleet id uses. None has a chord in the
    // bundled keymap; a user's keymap.json may give one.
    "weep/tests/jump-to-tool" => TestsJumpToTool, WORKSPACE;
    "weep/tests/rerun-failed" => TestsRerunFailed, WORKSPACE;
    "run/test/show-comparison-failure" => TestShowComparisonFailure, WORKSPACE;
    "weep/call-hierarchy" => CallHierarchy, EDITOR;
    "weep/call-hierarchy/jump-to-tool" => CallHierarchyJumpToTool, WORKSPACE;
    "weep/expand-macro" => ExpandMacro, EDITOR;
    // M12: Fleet's ids for a symbol's implementations and for what it
    // implements or overrides (`go-to-sub` replaces M9's
    // `weep/go-to-implementations`: Fleet had the id all along), and the
    // type hierarchy, which Fleet has no id for.
    "go-to-sub" => GoToImplementations, EDITOR;
    "go-to-super" => GoToSuper, EDITOR;
    "weep/type-hierarchy" => TypeHierarchy, EDITOR;
    // C and C++: clangd's `textDocument/switchSourceHeader` (Fleet has no
    // id for it).
    "weep/switch-source-header" => SwitchSourceHeader, EDITOR;
    "weep/linter/run" => LinterRun, WORKSPACE;
    "weep/linter/cancel" => LinterCancel, WORKSPACE;
    "weep/linter/use-check" => LinterUseCheck, WORKSPACE;
    "weep/linter/use-clippy" => LinterUseClippy, WORKSPACE;
    "weep/debug/memory/jump-to-tool" => DebugMemoryJumpToTool, WORKSPACE;
    "weep/debug/disassembly/jump-to-tool" => DebugDisassemblyJumpToTool, WORKSPACE;
    "weep/debug/parallel-stacks/jump-to-tool" => DebugParallelStacksJumpToTool, WORKSPACE;
    "weep/debug/add-data-breakpoint" => DebugAddDataBreakpoint, WORKSPACE;
    "weep/debug/show-in-memory" => DebugShowInMemory, WORKSPACE;
    // The build tool's tool, any build tool's; `weep/cargo/*` until
    // 2026-12-09, kept as aliases so a user's keymap naming them binds.
    // The C# and F# pack's rung 5: Fleet's ids for its solution tool are
    // spellings of the build tool's tool's.
    "weep/build/jump-to-tool" | "weep/cargo/jump-to-tool" | "dotnet/solution/jump-to-tool" | "dotnet/solution/new-tool" => CargoJumpToTool, WORKSPACE;
    "weep/build/refresh" | "weep/cargo/refresh" => CargoRefresh, WORKSPACE;
    "weep/coverage/jump-to-tool" => CoverageJumpToTool, WORKSPACE;
    // The C# and F# pack's rung 5 (`workspace/dotnet.rs`): Fleet's ids,
    // the solution tree's twins as spellings; WEEP's own restore.
    "dotnet/open-solution" => DotnetOpenSolution, WORKSPACE;
    "dotnet/set-solution" => DotnetSetSolution, WORKSPACE;
    "dotnet/close-active-solution" => DotnetCloseSolution, WORKSPACE;
    "dotnet/solution/build-solution" | "dotnet/solution-tree/build-solution" => DotnetBuildSolution, WORKSPACE;
    "dotnet/solution/rebuild-solution" | "dotnet/solution-tree/rebuild-solution" => DotnetRebuildSolution, WORKSPACE;
    "dotnet/solution/clean-up-solution" | "dotnet/solution-tree/clean-up-solution" => DotnetCleanSolution, WORKSPACE;
    "dotnet/solution/build-project" | "dotnet/solution-tree/build-project" => DotnetBuildProject, WORKSPACE;
    "weep/dotnet/restore" => DotnetRestore, WORKSPACE;
    "weep/coverage/run" => CoverageRun, WORKSPACE;
    "weep/coverage/clear" => CoverageClear, WORKSPACE;
    "weep/run/apply-fix" => RunApplyFix, WORKSPACE;
    // The databases pack, step 4: WEEP's own, no chord. All but the first
    // act on the Database tool's selected row.
    "weep/database/jump-to-tool" => DatabaseJumpToTool, WORKSPACE;
    "weep/database/connect" => DatabaseConnect, WORKSPACE;
    "weep/database/disconnect" => DatabaseDisconnect, WORKSPACE;
    "weep/database/refresh" => DatabaseRefresh, WORKSPACE;
    "weep/database/cancel" => DatabaseCancel, WORKSPACE;
    "weep/database/test-connection" => DatabaseTestConnection, WORKSPACE;
    "weep/database/copy-name" => DatabaseCopyName, WORKSPACE;
    "weep/database/copy-qualified-name" => DatabaseCopyQualifiedName, WORKSPACE;
    "weep/database/open-connections" => DatabaseOpenConnections, WORKSPACE;
    // The revisit's step 12: the connection form, and connections in and out.
    "weep/database/new-connection" => DatabaseNewConnection, WORKSPACE;
    "weep/database/edit-connection" => DatabaseEditConnection, WORKSPACE;
    "weep/database/rename-connection" => DatabaseRenameConnection, WORKSPACE;
    "weep/database/delete-connection" => DatabaseDeleteConnection, WORKSPACE;
    "weep/database/copy-connection" => DatabaseCopyConnection, WORKSPACE;
    "weep/database/paste-connections" => DatabasePasteConnections, WORKSPACE;
    "weep/database/import-datagrip" => DatabaseImportDataGrip, WORKSPACE;
    "weep/database/import-data" => DatabaseImportData, WORKSPACE;
    // Step 5, the SQL console. `run` is Ctrl+Enter in the bundled keymap,
    // bound in the editor's context so it goes before Fleet's
    // `editor/insert-new-line-below` there; outside a SQL file the
    // workspace lets the chord fall through to it.
    "weep/database/run" => DatabaseRun, EDITOR;
    "weep/database/run-file" => DatabaseRunFile, WORKSPACE;
    // Step 18: the query plan of the statement at the caret.
    "weep/database/explain" => DatabaseExplain, WORKSPACE;
    "weep/database/explain-analyze" => DatabaseExplainAnalyze, WORKSPACE;
    "weep/database/attach" => DatabaseAttach, WORKSPACE;
    "weep/database/commit" => DatabaseCommit, WORKSPACE;
    "weep/database/rollback" => DatabaseRollback, WORKSPACE;
    "weep/database/toggle-transaction-mode" => DatabaseToggleTransactionMode, WORKSPACE;
    "weep/database/output/jump-to-tool" => QueryOutputJumpToTool, WORKSPACE;
    // The revisit's step 9: WEEP's own, no chord.
    "weep/database/open-ddl" => DatabaseOpenDdl, WORKSPACE;
    "weep/database/reveal" => DatabaseReveal, WORKSPACE;
    // Step 14: the MCP server's entry in the workspace's `.mcp.json`.
    "weep/database/mcp/write-config" => DatabaseMcpWriteConfig, WORKSPACE;
    // The revisit's step 11: the active SQL file's connection's history.
    "weep/database/history" => DatabaseHistory, WORKSPACE;
    // M10: Fleet's own id, unbound in Fleet's keymaps as in WEEP's.
    "select-toolchain" => SelectToolchain, WORKSPACE;
    // The Java and Kotlin pack: Fleet's own id, unbound in Fleet's keymaps;
    // offered where a Java or Kotlin file is (`pack::LANGUAGE_ACTIONS`).
    "choose-jdk" => ChooseJdk, WORKSPACE;
    // The HTTP client, WEEP's own (Fleet has none): offered where a request
    // file is (`pack::LANGUAGE_ACTIONS`).
    "weep/http/select-environment" => SelectHttpEnvironment, WORKSPACE;
    // The databases pack, step 6: the data grid's own (`data_grid.rs`,
    // which binds their default chords in its context) and a CSV file's
    // table (`workspace/tables.rs`), WEEP's own: Fleet has no grid.
    "weep/grid/copy" => GridCopy, DATA_GRID;
    "weep/grid/select-all" => GridSelectAll, DATA_GRID;
    "weep/grid/select-row" => GridSelectRow, DATA_GRID;
    "weep/grid/select-column" => GridSelectColumn, DATA_GRID;
    "weep/grid/sort" => GridSort, DATA_GRID;
    "weep/grid/export-csv" => GridExportCsv, DATA_GRID;
    "weep/grid/next-page" => GridNextPage, DATA_GRID;
    "weep/grid/previous-page" => GridPreviousPage, DATA_GRID;
    "weep/grid/first-page" => GridFirstPage, DATA_GRID;
    "weep/grid/last-page" => GridLastPage, DATA_GRID;
    // Step 7, the grid's editing (`data_grid.rs`).
    "weep/grid/edit-cell" => GridEditCell, DATA_GRID;
    "weep/grid/set-null" => GridSetNull, DATA_GRID;
    "weep/grid/set-default" => GridSetDefault, DATA_GRID;
    "weep/grid/add-row" => GridAddRow, DATA_GRID;
    "weep/grid/delete-rows" => GridDeleteRows, DATA_GRID;
    "weep/grid/revert" => GridRevert, DATA_GRID;
    "weep/grid/revert-all" => GridRevertAll, DATA_GRID;
    "weep/grid/submit" => GridSubmit, DATA_GRID;
    "weep/grid/preview" => GridPreview, DATA_GRID;
    "weep/csv/toggle-table" => CsvToggleTable, WORKSPACE;
    "weep/csv/toggle-header" => CsvToggleHeader, WORKSPACE;
    "weep/grid/export" => GridExport, DATA_GRID;
    "weep/grid/export-tsv" => GridExportTsv, DATA_GRID;
    "weep/grid/export-json" => GridExportJson, DATA_GRID;
    "weep/grid/export-markdown" => GridExportMarkdown, DATA_GRID;
    "weep/grid/export-sql-inserts" => GridExportSqlInserts, DATA_GRID;
    "weep/csv/import" => CsvImport, WORKSPACE;
    "weep/grid/copy-as-markdown" => GridCopyAsMarkdown, DATA_GRID;
    "weep/grid/copy-as-sql-inserts" => GridCopyAsSqlInserts, DATA_GRID;
    // M10, the history lane: Fleet's ids, no chord in Fleet's keymap.
    "jump-to-snapshots-tool" => SnapshotsJumpToTool, WORKSPACE;
    "new-snapshots-tool" => NewSnapshotsTool, WORKSPACE;
    // M12: the TODO tool, WEEP's own (Fleet has none).
    "weep/todo/jump-to-tool" => TodoJumpToTool, WORKSPACE;
    "weep/todo/refresh" => TodoRefresh, WORKSPACE;
    // The frame rate counter (`frame_meter.rs`), WEEP's own; no chord.
    "weep/toggle-frame-rate" => ToggleFrameRate, WORKSPACE;
    // Vim mode's vimrc (`vim_rc.rs`), WEEP's own; no chord.
    "weep/vim/edit-rc" => EditVimRc, WORKSPACE;
    "weep/vim/reload-rc" => ReloadVimRc, WORKSPACE;
    // Helix mode's config (`helix.rs`), WEEP's own; no chord.
    "weep/helix/edit-config" => EditHelixConfig, WORKSPACE;
    "weep/helix/reload-config" => ReloadHelixConfig, WORKSPACE;
    // Helix's `:lsp-restart`: every language server started again.
    "weep/smart/restart-servers" => RestartLanguageServers, WORKSPACE;
    "jump-to-gallery-tool" => GalleryJumpToTool, WORKSPACE;
    "new-gallery-tool" => NewGalleryTool, WORKSPACE;
    // M12, the structure lane: Fleet's ids, no chord in Fleet's keymap.
    "jump-to-symbols-tree-tool" => SymbolsTreeJumpToTool, WORKSPACE;
    "new-symbols-tree-tool" => NewSymbolsTreeTool, WORKSPACE;
    // M12: the IDEs' two Structure switches, WEEP's own ids.
    "weep/symbols-tree/sort-alphabetically" => SymbolsTreeSortAlphabetically, WORKSPACE;
    "weep/symbols-tree/follow-caret" => SymbolsTreeFollowCaret, WORKSPACE;
    // M12: the Problems tool (`workspace/problems.rs`); no chord.
    "weep/problems/jump-to-tool" => ProblemsJumpToTool, WORKSPACE;
    // M10: snippets. `insert-snippet` expands the snippet whose prefix ends
    // at the caret, as Tab does (the forms probe). It is Ctrl+N in Fleet's
    // keymap, as `new-file` is; bound in the editor's context it goes first
    // there, and with no prefix to expand the editor lets the chord fall
    // through to New File. The placeholder ids have no chord in Fleet's
    // keymap: Tab and Shift+Tab move through a session as the editor's keys.
    "insert-snippet" => InsertSnippet, EDITOR;
    // WEEP's own: a list of the file's snippets to pick from (the IDEs'
    // Insert Live Template); Fleet has no such list. No chord.
    "weep/insert-live-template" => InsertLiveTemplate, WORKSPACE;
    "weep/goto/git" => GotoGit, WORKSPACE;
    // M12, WEEP's own: the IDEs' Recent Locations in the Goto frame (Fleet
    // has none); Ctrl+Shift+E in the `intellij` preset
    // (`assets/keymap/intellij-weep.json`).
    "weep/recent-locations" => RecentLocations, WORKSPACE;
    "weep/recent-changed-locations" => RecentChangedLocations, WORKSPACE;
    // M12: bookmarks, WEEP's own (Fleet has none); chords only in the
    // `intellij` preset (`assets/keymap/intellij-weep.json`).
    "weep/toggle-bookmark" => ToggleBookmark, EDITOR;
    "weep/next-bookmark" => NextBookmark, WORKSPACE;
    "weep/previous-bookmark" => PreviousBookmark, WORKSPACE;
    "weep/bookmarks/jump-to-tool" => BookmarksJumpToTool, WORKSPACE;
    // The leftovers (2026-12-24): the mnemonic chooser, a list made, and a
    // digit's toggle and jump each an id (the IDEs' Ctrl+Shift+digit and
    // Ctrl+digit, bound in `default.json` where Fleet's keymap leaves the
    // chord free: not Ctrl+Shift+0 and 7, Ctrl+0 and 9).
    "weep/bookmarks/toggle-with-mnemonic" => ToggleBookmarkWithMnemonic, WORKSPACE;
    "weep/bookmarks/new-list" => NewBookmarkList, WORKSPACE;
    "weep/bookmarks/toggle-1" => ToggleBookmark1, EDITOR;
    "weep/bookmarks/toggle-2" => ToggleBookmark2, EDITOR;
    "weep/bookmarks/toggle-3" => ToggleBookmark3, EDITOR;
    "weep/bookmarks/toggle-4" => ToggleBookmark4, EDITOR;
    "weep/bookmarks/toggle-5" => ToggleBookmark5, EDITOR;
    "weep/bookmarks/toggle-6" => ToggleBookmark6, EDITOR;
    "weep/bookmarks/toggle-7" => ToggleBookmark7, EDITOR;
    "weep/bookmarks/toggle-8" => ToggleBookmark8, EDITOR;
    "weep/bookmarks/toggle-9" => ToggleBookmark9, EDITOR;
    "weep/bookmarks/toggle-0" => ToggleBookmark0, EDITOR;
    "weep/bookmarks/goto-1" => GotoBookmark1, WORKSPACE;
    "weep/bookmarks/goto-2" => GotoBookmark2, WORKSPACE;
    "weep/bookmarks/goto-3" => GotoBookmark3, WORKSPACE;
    "weep/bookmarks/goto-4" => GotoBookmark4, WORKSPACE;
    "weep/bookmarks/goto-5" => GotoBookmark5, WORKSPACE;
    "weep/bookmarks/goto-6" => GotoBookmark6, WORKSPACE;
    "weep/bookmarks/goto-7" => GotoBookmark7, WORKSPACE;
    "weep/bookmarks/goto-8" => GotoBookmark8, WORKSPACE;
    "weep/bookmarks/goto-9" => GotoBookmark9, WORKSPACE;
    "weep/bookmarks/goto-0" => GotoBookmark0, WORKSPACE;
    "editor/next-placeholder" => NextPlaceholder, EDITOR;
    "editor/previous-placeholder" => PreviousPlaceholder, EDITOR;
    "editor/drop-placeholder" => DropPlaceholder, EDITOR;

    "arrow-up" => MoveUp, EDITOR + DIFF_TEXT;
    "arrow-down" => MoveDown, EDITOR + DIFF_TEXT;
    "arrow-left" => MoveLeft, EDITOR + DIFF_TEXT;
    "arrow-right" => MoveRight, EDITOR + DIFF_TEXT;
    "shift-arrow-up" => SelectUp, EDITOR + DIFF_TEXT;
    "shift-arrow-down" => SelectDown, EDITOR + DIFF_TEXT;
    "shift-arrow-left" => SelectLeft, EDITOR + DIFF_TEXT;
    "shift-arrow-right" => SelectRight, EDITOR + DIFF_TEXT;
    "home" => Home, EDITOR + DIFF_TEXT;
    "end" => End, EDITOR + DIFF_TEXT;
    "shift-home" => SelectHome, EDITOR + DIFF_TEXT;
    "shift-end" => SelectEnd, EDITOR + DIFF_TEXT;
    "page-up" => PageUp, EDITOR + DIFF_TEXT;
    "page-down" => PageDown, EDITOR + DIFF_TEXT;
    "shift-page-up" => SelectPageUp, EDITOR + DIFF_TEXT;
    "shift-page-down" => SelectPageDown, EDITOR + DIFF_TEXT;
    "editor/move-caret-to-start-of-document" => DocStart, EDITOR + DIFF_TEXT;
    "editor/move-caret-to-end-of-document" => DocEnd, EDITOR + DIFF_TEXT;
    "editor/move-caret-to-start-of-document-with-selection" => SelectDocStart, EDITOR + DIFF_TEXT;
    "editor/move-caret-to-end-of-document-with-selection" => SelectDocEnd, EDITOR + DIFF_TEXT;
    "editor/move-caret-to-previous-word" => WordLeft, EDITOR + DIFF_TEXT;
    "editor/move-caret-to-next-word" => WordRight, EDITOR + DIFF_TEXT;
    "editor/move-caret-to-previous-word-with-selection" => SelectWordLeft, EDITOR + DIFF_TEXT;
    "editor/move-caret-to-next-word-with-selection" => SelectWordRight, EDITOR + DIFF_TEXT;
    "delete-backward" => Backspace, EDITOR;
    "delete-forward" => Delete, EDITOR;
    "delete-word-backward" => DeleteWordBackward, EDITOR;
    "delete-word-forward" => DeleteWordForward, EDITOR;
    // Fleet binds these two on macOS alone (Cmd+Backspace; Cmd+Delete and
    // Ctrl+K); elsewhere they run from Go to Action.
    "editor/delete-backward-until-start-of-line" => DeleteToLineStart, EDITOR;
    "editor/delete-forward-until-end-of-line" => DeleteToLineEnd, EDITOR;
    // Ctrl+Down and Ctrl+Up (Ctrl+Shift on macOS): the structure's items.
    "editor/move-caret-to-next-symbol" => NextSymbol, EDITOR;
    "editor/move-caret-to-previous-symbol" => PreviousSymbol, EDITOR;
    "editor/delete-line" => DeleteLine, EDITOR;
    "editor/duplicate-line" => DuplicateLine, EDITOR;
    "move-line-up" => MoveLineUp, EDITOR;
    "move-line-down" => MoveLineDown, EDITOR;
    "confirm" | "insert-newline-character" | "wrap-line" => Newline, EDITOR;
    "editor/add-caret-above" => AddCaretAbove, EDITOR;
    "editor/add-caret-below" => AddCaretBelow, EDITOR;
    "editor/add-carets-to-ends-of-selected-lines" => AddCaretsToLineEnds, EDITOR;
    "select-next-occurrence" => SelectNextOccurrence, EDITOR;
    "select-all-occurrences" => SelectAllOccurrences, EDITOR;
    "unselect-occurrence" => UnselectOccurrence, EDITOR;
    "expand-selection" => ExpandSelection, EDITOR;
    "shrink-selection" => ShrinkSelection, EDITOR;
    "editor/move-caret-to-matching-bracket" => MoveToMatchingBracket, EDITOR;
    "editor/expand-folding" => ExpandFolding, EDITOR;
    "editor/collapse-folding" => CollapseFolding, EDITOR;
    "toggle-case" => ToggleCase, EDITOR;
    "comment-block" => CommentBlock, EDITOR;
    "editor/insert-new-line-below" => NewlineBelow, EDITOR;
    "editor/insert-new-line-above" => NewlineAbove, EDITOR;
    "tab" => Tab, EDITOR;
    // Fleet's Shift+Tab in the editor: the outdent `editor.rs` also binds.
    "remove-tab" => Outdent, EDITOR;
    "undo" => Undo, EDITOR;
    "redo" => Redo, EDITOR;
    "copy" => Copy, EDITOR + DIFF_TEXT + TREE_EDIT;
    "cut" => Cut, EDITOR + TREE_EDIT;
    "paste" => Paste, EDITOR + TREE_EDIT;
    "select-all" => SelectAll, EDITOR + DIFF_TEXT;
    "comment-line" => CommentLine, EDITOR;
    "join-lines" => JoinLines, EDITOR;
    "complete-statement" => CompleteStatement, EDITOR;
    "cancel" => Cancel, EDITOR + DIFF_TEXT + DATA_GRID;
}

/// Ids that are plain key names rather than commands; the Goto panel's
/// Actions list leaves them out, as Fleet's does not list "Up" or "Tab".
pub fn is_plain_key(id: &str) -> bool {
    matches!(
        id,
        "arrow-up"
            | "arrow-down"
            | "arrow-left"
            | "arrow-right"
            | "shift-arrow-up"
            | "shift-arrow-down"
            | "shift-arrow-left"
            | "shift-arrow-right"
            | "home"
            | "end"
            | "shift-home"
            | "shift-end"
            | "page-up"
            | "page-down"
            | "shift-page-up"
            | "shift-page-down"
            | "tab"
            | "remove-tab"
            | "confirm"
            | "cancel"
            | "delete-backward"
            | "delete-forward"
    )
}

/// Fleet's presentable name for an action id, as its Goto panel and menus
/// spell it: the last path segment, hyphens to spaces, each word capitalised,
/// with the few ids whose words are not plain English given by hand.
pub fn action_title(id: &str) -> String {
    let special = match id {
        "goto/everything" => Some("Go to Everything"),
        "goto/file" => Some("Go to File"),
        "weep/move-tab-into-new-window" => Some("Move into New Window"),
        "weep/copy-tab-into-new-window" => Some("Copy into New Window"),
        "goto/symbol" => Some("Go to Symbol"),
        "goto/action" => Some("Go to Action"),
        "goto/tool" => Some("Go to Tool"),
        "goto/line" => Some("Go to Line:Column"),
        "goto/recent-file" => Some("Go to Recent File"),
        "weep/goto/git" => Some("Go to Branch or Commit"),
        "goto/go-to-next-tab" => Some("Next Tab"),
        "goto/go-to-previous-tab" => Some("Previous Tab"),
        "find-in-path" => Some("Find in Files"),
        "replace-in-path" => Some("Replace in Files"),
        "search/jump-to-tool" => Some("Search"),
        "search/new-tool" => Some("New Search"),
        "files/jump-to-tool" => Some("Files"),
        "files/new-folder" => Some("New Folder"),
        "files/rename" => Some("Rename"),
        "files/delete" => Some("Delete"),
        "files/show-in-file-manager" => Some("Show in File Manager"),
        "copy-path" => Some("Copy Path"),
        "copy-relative-path" => Some("Copy Relative Path"),
        "tabs/close-all-tabs" => Some("Close All Tabs"),
        "show-about-dialog" => Some("About WEEP"),
        // The main menu's rows (`main_menu.rs`).
        "new-workspace" => Some("New Window"),
        "toggle-soft-wrap" => Some("Toggle Soft Wraps in Current Editor"),
        "help/show-documentation" => Some("WEEP Documentation"),
        // Fleet's File menu row.
        "open" => Some("Open..."),
        "open-in-associated-application" => Some("Open in Associated Application"),
        "edit-settings-file" => Some("Edit Settings File"),
        "edit-keymap-file" => Some("Edit Keymap File"),
        "open-settings" => Some("Settings"),
        "select-keymap" => Some("Select Keymap"),
        // Fleet's Actions list (the probe).
        "open-keymap" => Some("Edit Keymap..."),
        "select-theme" => Some("Select Theme"),
        "weep/show-settings-menu" => Some("Settings Menu"),
        "weep/configure-workspace" => Some("Configure Workspace..."),
        "open-plugins" => Some("Plugins..."),
        "weep/install-pack" => Some("Install Plugin from Disk..."),
        "editor/paste-from-history" => Some("Paste from History"),
        "editor/change-line-endings" => Some("Change Line Endings"),
        "editor/move-caret-to-start-of-document" => Some("Move Caret to Start of Document"),
        "editor/move-caret-to-end-of-document" => Some("Move Caret to End of Document"),
        "editor/add-carets-to-ends-of-selected-lines" => {
            Some("Add Carets to Ends of Selected Lines")
        }
        "notifications/toggle" => Some("Notifications"),
        "notifications/clear-all" => Some("Clear All Notifications"),
        "weep/show-smart-mode" => Some("Smart Mode"),
        "weep/show-workspace-menu" => Some("Workspace Menu"),
        "weep/maximize-editor" => Some("Maximize Editor / Restore Panels"),
        "weep/next-tool-tab" => Some("Next Tool Tab"),
        "weep/prev-tool-tab" => Some("Previous Tool Tab"),
        "weep/close-tool-tab" => Some("Close Tool Tab"),
        "weep/install-desktop-entry" => Some("Install Desktop Entry"),
        "weep/uninstall-desktop-entry" => Some("Uninstall Desktop Entry"),
        "git/commit/jump-to-tool" => Some("Commit"),
        "git/commit/new-tool" => Some("New Commit Tool"),
        "git/history/jump-to-tool" => Some("History"),
        "git/history/new-tool" => Some("New History Tool"),
        "git/file-history" => Some("File History"),
        "git/compare-with-branch" => Some("Compare with Branch..."),
        "git/compare-with-commit" => Some("Compare with Commit..."),
        "git/new-branch" => Some("Create New Branch..."),
        "git/branches" => Some("Branches"),
        "git/interline-toolbar/show-diff" => Some("Show Diff"),
        // The main menu's words for them (M10 git pass, menu-01).
        "git/fetch" => Some("Fetch"),
        "git/pull-and-push" => Some("Sync"),
        "git/init" => Some("Create Git Repository..."),
        "new-diff-tab-tool" => Some("Changed Files"),
        "diff/two-files" => Some("Compare Two Files"),
        "diff/with-clipboard" => Some("Compare with Clipboard"),
        "local-history/make-snapshot" => Some("Make Local History Snapshot"),
        // M5: the first six as Fleet's terminal menu spells them (batch 9),
        // the rest estimates.
        // M6: as the Run & Debug popup and its tooltips spell them (batch 11),
        // the rest estimates.
        "run-and-debug" => Some("Run & Debug"),
        "run/run-in-context" => Some("Run in Context"),
        "run/rerun" => Some("Rerun"),
        "stop-run-configurations" => Some("Stop Run Configurations"),
        "run/stop" => Some("Stop"),
        "run/edit-configurations" => Some("Edit Run Configurations..."),
        "run/delete-configuration" => Some("Delete Configuration"),
        "editor/go-to-next-problem" => Some("Next Problem"),
        "editor/go-to-previous-problem" => Some("Previous Problem"),
        "terminal/new-tool" => Some("New Terminal"),
        "terminal/new-with-profile" => Some("New Terminal With Profile..."),
        "terminal/copy" => Some("Copy"),
        "terminal/paste" => Some("Paste"),
        "select-all-terminal" => Some("Select All"),
        "terminal/clear" => Some("Clear"),
        "terminal/toggle" => Some("Toggle Terminal"),
        "terminal/jump-to-tool" => Some("Terminal"),
        "terminal/select-default-profile" => Some("Select Default Terminal Profile"),
        "terminal/edit-profiles" => Some("Edit Terminal Profiles"),
        // M7: as Fleet's editor menu spells them (batch 7 caught Quick
        // Fixes..., Reformat Code, Go To and Refactor); the rest estimates.
        "completion" => Some("Code Completion"),
        "smart-completion" => Some("Smart Code Completion"),
        "show-parameter-info" => Some("Show Parameter Info"),
        "show-documentation" => Some("Show Documentation"),
        "go-to-declaration" => Some("Go to Declaration"),
        "go-to-type-declaration" => Some("Go to Type Declaration"),
        "find-usages" => Some("Find Usages"),
        // Fleet's Actions list: "Rename Symbol..." (M10 pass).
        "rename" => Some("Rename Symbol..."),
        "quick-fixes" => Some("Quick Fixes..."),
        "apply-primary-quick-fix" => Some("Apply Primary Quick Fix"),
        "reformat-code" => Some("Reformat Code"),
        "optimize-imports" => Some("Optimize Imports"),
        "back" => Some("Back"),
        "forward" => Some("Forward"),
        // M8: batch 13's Go to Action for "breakpoint" settled the breakpoint
        // rows and the tools' "Jump to X Tool" / "New X Tool" (Fleet's list
        // has no bare tool row: that is `goto/tool`'s); the rest estimates,
        // in IntelliJ's words where Fleet's family shares them.
        "debug/debug-in-context" => Some("Debug in Context"),
        "debug/resume" => Some("Resume"),
        "debug/pause" => Some("Pause"),
        "debug/step-over" => Some("Step Over"),
        "debug/step-into" => Some("Step Into"),
        "debug/force-step-into" => Some("Force Step Into"),
        "debug/step-out" => Some("Step Out"),
        "debug/stop" => Some("Stop Debugging"),
        "debug/toggle-breakpoint" => Some("Toggle Breakpoint"),
        // Fleet's title with the caret on an enabled breakpoint (batch 13);
        // a disabled one's ("Enable Breakpoint") is unprobed.
        "debug/toggle-enabled-breakpoint" => Some("Disable Breakpoint"),
        "debug/remove-breakpoint" => Some("Remove Breakpoint"),
        "debug/add-watch" => Some("Add Watch"),
        "debug/edit-watch" => Some("Edit Watch"),
        "debug/delete-watch" => Some("Delete Watch"),
        // Estimate: IntelliJ's title (Fleet's unprobed).
        "debug/drop-frame" => Some("Drop Frame"),
        // Estimate: IntelliJ's title (Fleet's unprobed).
        "debug/reload-changed-classes" => Some("Reload Changed Classes"),
        // Fleet's status item's words for it (observed, `docs/java.md`).
        "choose-jdk" => Some("Select JDK"),
        // WEEP's own words (estimate).
        "weep/http/select-environment" => Some("Select HTTP Environment"),
        "debug/quick-evaluate-expression" => Some("Quick Evaluate Expression"),
        "debug/jump-to-tool" => Some("Jump to Debug Tool"),
        "debug/new-tool" => Some("New Debug Tool"),
        "debug/breakpoints/jump-to-tool" => Some("Jump to Breakpoints Tool"),
        "new-breakpoints-tool" => Some("New Breakpoints Tool"),
        "debug/console/jump-to-tool" => Some("Jump to Debugger Console Tool"),
        "debug/console/new-tool" => Some("New Debugger Console Tool"),
        "debugger/attach-to-process" => Some("Attach to Process..."),
        // Fleet 1.48's Actions list (seen 2026-12-22, `docs/fleet-probe.md`).
        "python/console/jump-to-tool" => Some("Jump to Python REPL Tool"),
        "python/console/new-tool" => Some("New Python REPL Tool"),
        // Fleet's descriptions are "Opens a new Docker tool" and "Opens the
        // Docker tool if hidden and moves the application focus there"; the
        // titles in the form of its other tools' (estimates).
        "docker/jump-to-tool" => Some("Jump to Docker Tool"),
        "docker/new-tool" => Some("New Docker Tool"),
        "docker/item-context-menu/delete" => Some("Delete Docker Item"),
        // The C# and F# pack's rung 5: Fleet's ids, whose titles were not
        // seen (Fleet's .NET plugin does not load in the probe): WEEP's
        // words, estimates.
        "dotnet/open-solution" => Some("Open Solution..."),
        "dotnet/set-solution" => Some("Set as Active Solution"),
        "dotnet/close-active-solution" => Some("Close Active Solution"),
        "dotnet/solution/build-solution" => Some("Build Solution"),
        "dotnet/solution/rebuild-solution" => Some("Rebuild Solution"),
        "dotnet/solution/clean-up-solution" => Some("Clean Solution"),
        "dotnet/solution/build-project" => Some("Build Project"),
        "weep/dotnet/restore" => Some("Restore NuGet Packages"),
        // WEEP's own words (estimates).
        "weep/python/console/send" => Some("Send to Python REPL"),
        "weep/python/console/interrupt" => Some("Interrupt Python REPL"),
        "weep/python/console/restart" => Some("Restart Python REPL"),
        // The C# and F# pack's rung 6: WEEP's own words (estimates).
        "weep/dotnet/show-il-code" => Some("Show IL Code"),
        "weep/dotnet/show-decompiled-code" => Some("Show Decompiled C#"),
        "weep/dotnet/paste-json-as-classes" => Some("Paste JSON as Classes"),
        "weep/dotnet/paste-json-as-records" => Some("Paste JSON as Records"),
        "weep/goto-test" => Some("Go to Test or Tested Code"),
        "weep/fsharp/interactive/jump-to-tool" => Some("Jump to F# Interactive Tool"),
        "weep/fsharp/interactive/new-tool" => Some("New F# Interactive Tool"),
        "weep/fsharp/interactive/send" => Some("Send to F# Interactive"),
        "weep/fsharp/interactive/interrupt" => Some("Interrupt F# Interactive"),
        "weep/fsharp/interactive/restart" => Some("Restart F# Interactive"),
        "weep/dotnet/packages/jump-to-tool" => Some("Jump to NuGet Packages Tool"),
        "weep/dotnet/packages/check" => Some("Check NuGet Packages"),
        // `weep_run::dotnet::ef::Command::title`'s words.
        "weep/dotnet/ef/migrations-add" => Some("EF Core: Add Migration..."),
        "weep/dotnet/ef/migrations-list" => Some("EF Core: List Migrations"),
        "weep/dotnet/ef/migrations-remove" => Some("EF Core: Remove Last Migration"),
        "weep/dotnet/ef/migrations-script" => Some("EF Core: Generate SQL Script..."),
        "weep/dotnet/ef/database-update" => Some("EF Core: Update Database..."),
        "weep/dotnet/ef/database-drop" => Some("EF Core: Drop Database"),
        "weep/dotnet/ef/dbcontext-list" => Some("EF Core: List DbContexts"),
        "weep/dotnet/ef/dbcontext-info" => Some("EF Core: DbContext Information"),
        // M9: WEEP's own words (Fleet has none of these surfaces), the
        // tools' rows in the form batch 13 settled ("Jump to X Tool").
        "weep/tests/jump-to-tool" => Some("Jump to Tests Tool"),
        "weep/tests/rerun-failed" => Some("Rerun Failed Tests"),
        // Estimate: IntelliJ's title (Fleet's unprobed).
        "run/test/show-comparison-failure" => Some("Show Comparison Failure"),
        "weep/call-hierarchy" => Some("Call Hierarchy"),
        "weep/call-hierarchy/jump-to-tool" => Some("Jump to Hierarchy Tool"),
        // M12: the Symbols tool's two switches.
        "weep/symbols-tree/sort-alphabetically" => Some("Symbols: Sort Alphabetically"),
        "weep/symbols-tree/follow-caret" => Some("Symbols: Follow Caret"),
        "weep/expand-macro" => Some("Expand Macro"),
        "go-to-sub" => Some("Go to Implementations"),
        "go-to-super" => Some("Go to Super"),
        "weep/type-hierarchy" => Some("Type Hierarchy"),
        "weep/switch-source-header" => Some("Switch Header/Source"),
        "weep/linter/run" => Some("Run Linter"),
        "weep/linter/cancel" => Some("Cancel Linter"),
        "weep/linter/use-check" => Some("Lint with cargo check"),
        "weep/linter/use-clippy" => Some("Lint with Clippy"),
        "weep/debug/memory/jump-to-tool" => Some("Jump to Memory Tool"),
        "weep/debug/disassembly/jump-to-tool" => Some("Jump to Disassembly Tool"),
        "weep/debug/parallel-stacks/jump-to-tool" => Some("Jump to Parallel Stacks Tool"),
        "weep/debug/add-data-breakpoint" => Some("Add Data Breakpoint"),
        "weep/debug/show-in-memory" => Some("Show in Memory"),
        "weep/build/jump-to-tool" => Some("Jump to Cargo Tool"),
        "weep/build/refresh" => Some("Refresh Cargo Projects"),
        "weep/coverage/jump-to-tool" => Some("Jump to Coverage Tool"),
        "weep/coverage/run" => Some("Run with Coverage"),
        "weep/coverage/clear" => Some("Clear Coverage"),
        "weep/todo/jump-to-tool" => Some("Jump to TODO Tool"),
        "weep/todo/refresh" => Some("Refresh TODO"),
        // WEEP's words (estimate: Fleet has no such action).
        "weep/toggle-frame-rate" => Some("Toggle Frame Rate Counter"),
        "weep/vim/edit-rc" => Some("Edit Vim RC File"),
        "weep/vim/reload-rc" => Some("Reload Vim RC File"),
        "weep/helix/edit-config" => Some("Edit Helix Config File"),
        "weep/helix/reload-config" => Some("Reload Helix Config File"),
        "weep/smart/restart-servers" => Some("Restart Language Servers"),
        "weep/run/apply-fix" => Some("Apply Suggested Fix"),
        // M12: WEEP's words (estimate, Fleet has no bookmarks), the tool's
        // row in the form "Jump to X Tool".
        "weep/toggle-bookmark" => Some("Toggle Bookmark"),
        "weep/next-bookmark" => Some("Next Bookmark"),
        "weep/previous-bookmark" => Some("Previous Bookmark"),
        "weep/bookmarks/jump-to-tool" => Some("Jump to Bookmarks Tool"),
        "weep/bookmarks/toggle-with-mnemonic" => Some("Toggle Bookmark with Mnemonic..."),
        "weep/bookmarks/new-list" => Some("New Bookmark List"),
        "weep/bookmarks/toggle-1" => Some("Toggle Bookmark 1"),
        "weep/bookmarks/toggle-2" => Some("Toggle Bookmark 2"),
        "weep/bookmarks/toggle-3" => Some("Toggle Bookmark 3"),
        "weep/bookmarks/toggle-4" => Some("Toggle Bookmark 4"),
        "weep/bookmarks/toggle-5" => Some("Toggle Bookmark 5"),
        "weep/bookmarks/toggle-6" => Some("Toggle Bookmark 6"),
        "weep/bookmarks/toggle-7" => Some("Toggle Bookmark 7"),
        "weep/bookmarks/toggle-8" => Some("Toggle Bookmark 8"),
        "weep/bookmarks/toggle-9" => Some("Toggle Bookmark 9"),
        "weep/bookmarks/toggle-0" => Some("Toggle Bookmark 0"),
        "weep/bookmarks/goto-1" => Some("Go to Bookmark 1"),
        "weep/bookmarks/goto-2" => Some("Go to Bookmark 2"),
        "weep/bookmarks/goto-3" => Some("Go to Bookmark 3"),
        "weep/bookmarks/goto-4" => Some("Go to Bookmark 4"),
        "weep/bookmarks/goto-5" => Some("Go to Bookmark 5"),
        "weep/bookmarks/goto-6" => Some("Go to Bookmark 6"),
        "weep/bookmarks/goto-7" => Some("Go to Bookmark 7"),
        "weep/bookmarks/goto-8" => Some("Go to Bookmark 8"),
        "weep/bookmarks/goto-9" => Some("Go to Bookmark 9"),
        "weep/bookmarks/goto-0" => Some("Go to Bookmark 0"),
        "weep/database/jump-to-tool" => Some("Jump to Database Tool"),
        "weep/database/connect" => Some("Connect to Database"),
        "weep/database/disconnect" => Some("Disconnect from Database"),
        "weep/database/refresh" => Some("Refresh Database"),
        "weep/database/cancel" => Some("Cancel Running Statement"),
        "weep/database/test-connection" => Some("Test Connection"),
        "weep/database/copy-name" => Some("Copy Database Object's Name"),
        "weep/database/copy-qualified-name" => Some("Copy Database Object's Qualified Name"),
        "weep/database/open-connections" => Some("Open Connections File"),
        "weep/database/new-connection" => Some("New Database Connection"),
        "weep/database/edit-connection" => Some("Edit Database Connection"),
        "weep/database/rename-connection" => Some("Rename Database Connection"),
        "weep/database/delete-connection" => Some("Delete Database Connection"),
        "weep/database/copy-connection" => Some("Copy Database Connection"),
        "weep/database/paste-connections" => Some("Paste Database Connections"),
        "weep/database/import-datagrip" => Some("Import Connections from DataGrip"),
        "weep/database/import-data" => Some("Import Data from File..."),
        "weep/database/run" => Some("Run Statement"),
        "weep/database/run-file" => Some("Run SQL File"),
        "weep/database/explain" => Some("Explain Plan"),
        "weep/database/explain-analyze" => Some("Explain Plan with Run"),
        "weep/database/attach" => Some("Choose Connection for SQL File"),
        "weep/database/commit" => Some("Commit Transaction"),
        "weep/database/rollback" => Some("Roll Back Transaction"),
        "weep/database/toggle-transaction-mode" => Some("Toggle Manual Transactions"),
        "weep/database/output/jump-to-tool" => Some("Jump to Query Output Tool"),
        "weep/database/open-ddl" => Some("Show Database Object's SQL Definition"),
        "weep/database/reveal" => Some("Select in Database Tool"),
        "weep/database/mcp/write-config" => Some("Add the Database Server for Agents to .mcp.json"),
        "weep/database/history" => Some("Show Query History"),
        "weep/problems/jump-to-tool" => Some("Jump to Problems Tool"),
        "weep/grid/copy" => Some("Copy Cells"),
        "weep/grid/select-all" => Some("Select All Cells"),
        "weep/grid/select-row" => Some("Select Row"),
        "weep/grid/select-column" => Some("Select Column"),
        "weep/grid/sort" => Some("Sort Loaded Rows by Column"),
        "weep/grid/export-csv" => Some("Export to CSV..."),
        "weep/grid/next-page" => Some("Next Page"),
        "weep/grid/previous-page" => Some("Previous Page"),
        "weep/grid/first-page" => Some("First Page"),
        "weep/grid/last-page" => Some("Last Page"),
        "weep/grid/edit-cell" => Some("Edit Cell"),
        "weep/grid/set-null" => Some("Set NULL"),
        "weep/grid/set-default" => Some("Set Default"),
        "weep/grid/add-row" => Some("Add Row"),
        "weep/grid/delete-rows" => Some("Delete Rows"),
        "weep/grid/revert" => Some("Revert Selected Changes"),
        "weep/grid/revert-all" => Some("Revert All Changes"),
        "weep/grid/submit" => Some("Submit Changes"),
        "weep/grid/preview" => Some("Preview Pending Statements"),
        "weep/csv/toggle-table" => Some("Show as Table"),
        "weep/csv/toggle-header" => Some("First Row Is Header"),
        "weep/grid/export" => Some("Export..."),
        "weep/grid/export-tsv" => Some("Export to TSV..."),
        "weep/grid/export-json" => Some("Export to JSON..."),
        "weep/grid/export-markdown" => Some("Export to Markdown..."),
        "weep/grid/export-sql-inserts" => Some("Export to SQL INSERT Statements..."),
        "weep/csv/import" => Some("Import File into Database Table..."),
        "weep/grid/copy-as-markdown" => Some("Copy as Markdown Table"),
        "weep/grid/copy-as-sql-inserts" => Some("Copy as SQL INSERT Statements"),
        "confirm" => Some("Enter"),
        "arrow-up" => Some("Up"),
        "arrow-down" => Some("Down"),
        "arrow-left" => Some("Left"),
        "arrow-right" => Some("Right"),
        _ => None,
    };
    if let Some(s) = special {
        return s.to_string();
    }
    let tail = id.rsplit('/').next().unwrap_or(id);
    tail.split('-')
        .filter(|w| !w.is_empty())
        .map(|w| match w {
            "to" | "of" | "in" | "the" | "from" | "with" | "and" | "or" | "a" => w.to_string(),
            _ => {
                let mut c = w.chars();
                match c.next() {
                    Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Fleet's preset file named `preset` (parsed) over `keymap`: a preset
/// replaces Fleet's chords for the actions it names. WEEP's own actions take
/// their chords for that preset (`assets::preset_extras`: the IDE's
/// defaults, in Fleet's keymap format) where it leaves them free on
/// `platform` (`weep_keymap::Keymap::merge_preset`).
pub fn merge_preset(keymap: &mut Keymap, preset: &str, file: Keymap, platform: Platform) {
    let own = crate::assets::preset_extras(preset).and_then(|text| {
        Keymap::parse(text)
            .map_err(|e| eprintln!("weep: WEEP's chords for {preset}: {e:#}"))
            .ok()
            .map(|k| k.with_source(weep_keymap::Source::Weep))
    });
    keymap.merge_preset(file.with_source(weep_keymap::Source::Preset), own, platform);
}

/// The keymap in effect: the preset the `keymap` setting names (a file in
/// `~/.config/weep/keymaps/`, else the bundled Fleet defaults) under the
/// user's own file.
pub fn load(preset: &str) -> Keymap {
    load_reporting(preset).0
}

/// Where a preset's file is looked for: WEEP bundles none of Fleet's
/// presets but its own, so the user copies Fleet's file there.
pub fn preset_file(preset: &str) -> Option<std::path::PathBuf> {
    weep_settings::weep_config_dir().map(|d| d.join("keymaps").join(format!("{preset}.json")))
}

/// [`load`], with the preset's file when it was looked for and not found.
fn load_reporting(preset: &str) -> (Keymap, Option<std::path::PathBuf>) {
    let mut missing = None;
    let mut keymap = match Keymap::parse(crate::assets::DEFAULT_KEYMAP) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("weep: the bundled keymap does not parse: {e:#}");
            Keymap::default()
        }
    };
    if !preset.is_empty() && preset != "fleet" {
        let file = preset_file(preset);
        match file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(text) => match Keymap::parse(&text) {
                Ok(p) => merge_preset(&mut keymap, preset, p, Platform::current()),
                Err(e) => eprintln!("weep: keymap preset {preset}: {e:#}"),
            },
            None => {
                eprintln!(
                    "weep: keymap preset {preset:?} not found; copy Fleet's {preset}.json to {}",
                    file.as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default()
                );
                missing = file;
            }
        }
    }
    if let Some(path) = crate::settings::keymap_file() {
        if let Ok(text) = std::fs::read_to_string(&path) {
            match Keymap::parse(&text) {
                Ok(user) => keymap.merge(user.with_source(weep_keymap::Source::User)),
                Err(e) => eprintln!("weep: {} does not parse: {e:#}", path.display()),
            }
        }
    }
    (keymap, missing)
}

/// The keymap bound now, with what it was made from: the `keymap` preset
/// and the user's `keymap.json` as it was on disk. A global, so the Keymap
/// tab lists what is bound and a change of either is bound again
/// ([`refresh`]).
#[derive(Clone, Debug, Default)]
pub struct Loaded {
    pub keymap: Keymap,
    pub preset: String,
    stamp: Option<std::time::SystemTime>,
}

impl Global for Loaded {}

/// The bindings [`bind`] makes carry this mark, so [`refresh`] can take
/// them out and leave every other binding (the components' own keys, the
/// popups', those a tool binds when first opened) where it was.
const KEYMAP_META: gpui::KeyBindingMetaIndex = gpui::KeyBindingMetaIndex(0x7EE9);

/// The mark of the ones the user's own `keymap.json` gives. gpui lets a
/// `NoAction` silence only the bindings whose mark is as high as its own or
/// higher, so what a component keeps for itself with [`COMPONENT_META`]
/// (`terminal::bind_keys`' Ctrl+digits) goes before the bundled keymap and
/// a preset, and what the user bound goes before the component.
const USER_META: gpui::KeyBindingMetaIndex = gpui::KeyBindingMetaIndex(0x7EE7);
pub const COMPONENT_META: gpui::KeyBindingMetaIndex = gpui::KeyBindingMetaIndex(0x7EE8);
/// A component's `NoAction` that goes before every binding, the user's too
/// (the terminal's Escape), as one without a mark.
pub const EVERY_META: gpui::KeyBindingMetaIndex = gpui::KeyBindingMetaIndex(0);

fn meta_of(source: weep_keymap::Source) -> gpui::KeyBindingMetaIndex {
    match source {
        weep_keymap::Source::User => USER_META,
        _ => KEYMAP_META,
    }
}

fn keymap_stamp() -> Option<std::time::SystemTime> {
    crate::settings::keymap_file()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok())
}

fn current_preset(cx: &App) -> String {
    cx.global::<crate::settings::AppSettings>()
        .settings
        .keymap()
        .to_string()
}

/// The first binding: the `keymap` setting's preset under the user's file.
pub fn init(cx: &mut App) {
    let preset = current_preset(cx);
    let stamp = keymap_stamp();
    let keymap = load(&preset);
    bind(&keymap, cx);
    cx.set_global(Hints::from_keymap(&keymap));
    cx.set_global(Loaded {
        keymap,
        preset,
        stamp,
    });
}

/// Binds the keymap again when the `keymap` setting or the user's
/// `keymap.json` changed since it was bound (the Keymap selector, the
/// Keymap tab, the file edited by hand): its bindings replaced in place,
/// the hints remade. A preset whose file is missing is said in a window.
pub fn refresh(cx: &mut App) {
    rebind(false, cx);
}

/// The user's `keymap.json` was just written (the Keymap tab): bound again
/// whatever its time says, two writes in one tick of the file system's
/// clock being one time.
pub fn reload(cx: &mut App) {
    rebind(true, cx);
}

fn rebind(force: bool, cx: &mut App) {
    let preset = current_preset(cx);
    let stamp = keymap_stamp();
    // Not bound yet: `init` binds it first.
    let Some(loaded) = cx.try_global::<Loaded>() else {
        return;
    };
    if !force && loaded.preset == preset && loaded.stamp == stamp {
        return;
    }
    let preset_changed = loaded.preset != preset;
    let (keymap, missing) = load_reporting(&preset);
    let old: Vec<KeyBinding> = cx.key_bindings().borrow().bindings().cloned().collect();
    let ours = |b: &KeyBinding| matches!(b.meta(), Some(KEYMAP_META | USER_META));
    let at = old.iter().position(ours).unwrap_or(old.len());
    let mut all: Vec<KeyBinding> = old[..at].iter().filter(|b| !ours(b)).cloned().collect();
    all.extend(bindings_of(&keymap, cx));
    all.extend(old[at..].iter().filter(|b| !ours(b)).cloned());
    cx.clear_key_bindings();
    cx.bind_keys(all);
    cx.set_global(Hints::from_keymap(&keymap));
    cx.set_global(Loaded {
        keymap,
        preset: preset.clone(),
        stamp,
    });
    if let (true, Some(file)) = (preset_changed, missing) {
        crate::workspace::notify_keymap_missing(preset_title(&preset), file, cx);
    }
    cx.refresh_windows();
}

/// The presets Fleet's Keymap selector lists, in its order: the `keymap`
/// setting's value and the row's name.
pub const PRESETS: &[(&str, &str)] = &[
    ("fleet", "Fleet"),
    ("intellij", "IntelliJ IDEA"),
    ("eclipse", "Eclipse"),
    ("vscode", "VS Code"),
    ("sublimeText", "Sublime Text"),
    ("emacs", "Emacs"),
];

/// A preset's name as the selector and the Settings tool write it.
pub fn preset_title(preset: &str) -> String {
    PRESETS
        .iter()
        .find(|(id, _)| *id == preset)
        .map(|(_, t)| t.to_string())
        .or_else(|| match preset {
            "ij-classic" => Some("IntelliJ IDEA Classic".into()),
            "visual-studio" => Some("Visual Studio".into()),
            _ => None,
        })
        .unwrap_or_else(|| preset.to_string())
}

/// A chord in Fleet's tooltip spelling for this platform ("Ctrl+Shift+F" on
/// Windows and Linux, "⇧⌘F" on macOS; a sequence as "Ctrl+Shift+G Ctrl+Shift+A",
/// as Fleet's main menu and tooltips write it, M10 git pass).
pub fn presentable(chord: &str) -> String {
    presentable_on(chord, Platform::current())
}

/// [`presentable`] for a platform. macOS spells a chord the system's way:
/// the modifier glyphs in the order ⌃⌥⇧⌘ with no separators, then the key,
/// as the menu bar does (fourteenth pass: an estimate, Fleet's own macOS
/// tooltips not yet captured).
pub fn presentable_on(chord: &str, platform: Platform) -> String {
    chord
        .split_whitespace()
        .map(|chord| match platform {
            Platform::Mac => mac_chord(chord),
            _ => fleet_order(chord)
                .into_iter()
                .map(|part| {
                    // M10 (problems-forms pass): Fleet writes Return as
                    // "Enter" ("Alt+Shift+Enter", `f-hover-err3.png`).
                    if part.eq_ignore_ascii_case("return") {
                        return "Enter".to_string();
                    }
                    // Fleet's menu writes the key itself: "Ctrl+Shift+`",
                    // "Ctrl+." (eleventh pass), not the keymap's name for it.
                    if let Some(glyph) = punctuation(&part.to_ascii_lowercase()) {
                        return glyph.to_string();
                    }
                    // Fleet's main menu: "Ctrl+Page Up", "Ctrl+Page Down" (Goto's
                    // tab rows, the 2026-12-18 Linux menu pass).
                    match part.to_ascii_lowercase().as_str() {
                        "pageup" | "page_up" => return "Page Up".to_string(),
                        "pagedown" | "page_down" => return "Page Down".to_string(),
                        _ => {}
                    }
                    // Fleet's Keymap tab: "Ctrl+Shift+Numpad /", "Numpad Enter".
                    if let Some(key) = numpad(&part.to_ascii_lowercase()) {
                        return key;
                    }
                    let mut c = part.chars();
                    match c.next() {
                        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join("+")
                .replace("Digit", "")
                .replace("Cmd", "⌘"),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A chord's parts with the modifiers in Fleet's order, Ctrl, Alt, Shift,
/// then the rest (Fleet shows "Alt+Shift+R", "Alt+Shift+F", "Ctrl+Shift+E"
/// whatever order the keymap writes them in; M10, problems-forms pass).
fn fleet_order(chord: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = chord.split('-').collect();
    if parts.len() > 1 {
        let key = parts.pop().unwrap_or_default();
        let rank = |m: &str| match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => 0,
            "alt" | "option" => 1,
            "shift" => 2,
            _ => 3,
        };
        parts.sort_by_key(|m| rank(m));
        parts.push(key);
    }
    parts
}

/// The character a punctuation key's keymap name stands for.
/// A numeric keypad key as Fleet's Keymap tab writes it ("Numpad /",
/// "Numpad Enter", "Numpad 7").
fn numpad(key: &str) -> Option<String> {
    let rest = key.strip_prefix("numpad")?;
    let name = match rest {
        "enter" => "Enter",
        "divide" => "/",
        "multiply" => "*",
        "subtract" => "-",
        "add" => "+",
        "decimal" => ".",
        d if !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) => d,
        _ => return None,
    };
    Some(format!("Numpad {name}"))
}

fn punctuation(key: &str) -> Option<&'static str> {
    Some(match key {
        "period" => ".",
        "comma" => ",",
        "slash" => "/",
        "backslash" => "\\",
        "semicolon" => ";",
        "quote" | "apostrophe" => "'",
        "backquote" | "grave" | "graveaccent" | "backtick" => "`",
        "minus" => "-",
        "equals" | "equal" | "equalssign" => "=",
        "plus" => "+",
        "leftbracket" | "openbracket" => "[",
        "rightbracket" | "closebracket" => "]",
        _ => return None,
    })
}

/// A chord written into Fleet's own text (a placeholder, a menu row): Fleet's
/// words as measured on Windows and Linux, the chord in macOS's spelling
/// on a Mac.
pub fn chord_text(fleet_text: &str, mac_chord: &str) -> String {
    if cfg!(target_os = "macos") {
        presentable_on(mac_chord, Platform::Mac)
    } else {
        fleet_text.to_string()
    }
}

/// One chord in macOS's spelling: `cmd-shift-f` → `⇧⌘F`.
fn mac_chord(chord: &str) -> String {
    let mut parts: Vec<&str> = chord.split('-').collect();
    // A chord ending in the "-" key itself splits into an empty last part.
    if parts.len() >= 2 && parts.last() == Some(&"") {
        parts.pop();
        let n = parts.len();
        parts[n - 1] = "minus";
    }
    let Some((key, mods)) = parts.split_last() else {
        return String::new();
    };
    let has = |names: &[&str]| {
        mods.iter()
            .any(|m| names.contains(&m.to_ascii_lowercase().as_str()))
    };
    let mut out = String::new();
    for (names, glyph) in [
        (&["ctrl", "control"][..], "⌃"),
        (&["alt", "option"][..], "⌥"),
        (&["shift"][..], "⇧"),
        (&["cmd", "command", "meta", "super", "win"][..], "⌘"),
    ] {
        if has(names) {
            out.push_str(glyph);
        }
    }
    let k = key.to_ascii_lowercase();
    let name = match k.as_str() {
        "return" | "enter" | "numpadenter" => "↩".to_string(),
        "backspace" => "⌫".to_string(),
        "delete" | "del" => "⌦".to_string(),
        "escape" | "esc" => "⎋".to_string(),
        "tab" => "⇥".to_string(),
        "space" => "Space".to_string(),
        "insert" => "Insert".to_string(),
        "up" => "↑".to_string(),
        "down" => "↓".to_string(),
        "left" => "←".to_string(),
        "right" => "→".to_string(),
        "home" => "↖".to_string(),
        "end" => "↘".to_string(),
        "pageup" | "page_up" => "⇞".to_string(),
        "pagedown" | "page_down" => "⇟".to_string(),
        "period" | "numpaddecimal" => ".".to_string(),
        "comma" => ",".to_string(),
        "slash" | "numpaddivide" => "/".to_string(),
        "backslash" => "\\".to_string(),
        "semicolon" => ";".to_string(),
        "quote" | "apostrophe" => "'".to_string(),
        "backquote" | "grave" | "graveaccent" | "backtick" => "`".to_string(),
        "minus" | "numpadsubtract" => "-".to_string(),
        "equals" | "equal" | "equalssign" => "=".to_string(),
        "plus" | "numpadadd" => "+".to_string(),
        "leftbracket" | "openbracket" => "[".to_string(),
        "rightbracket" | "closebracket" => "]".to_string(),
        _ => {
            let k = k
                .strip_prefix("digit")
                .or_else(|| k.strip_prefix("numpad"))
                .unwrap_or(&k);
            k.to_uppercase()
        }
    };
    out + &name
}

/// Every action's first chord, for the menus and the Goto panel; a global
/// so a view can read it in `render`.
#[derive(Clone, Debug, Default)]
pub struct Hints(HashMap<String, String>);

impl Global for Hints {}

impl Hints {
    pub fn from_keymap(keymap: &Keymap) -> Hints {
        let mut map = HashMap::new();
        for r in keymap.resolved(Platform::current()) {
            map.entry(r.action.clone())
                .or_insert_with(|| presentable(&r.chord));
        }
        // M10: Fleet's Go to Action shows `insert-snippet`'s shortcut as Tab
        // (the forms probe, `snippets-action-row-js.png`), not its Ctrl+N.
        map.insert("insert-snippet".to_string(), presentable("tab"));
        // An id the keymap binds only by another spelling (a user's file
        // naming `weep/cargo/refresh`) shows that chord under its own.
        for id in ACTION_IDS {
            if !map.contains_key(*id) {
                if let Some(chord) = aliases_of(id).iter().find_map(|a| map.get(*a)).cloned() {
                    map.insert(id.to_string(), chord);
                }
            }
        }
        Hints(map)
    }

    pub fn get(&self, action: &str) -> Option<&str> {
        self.0.get(action).map(String::as_str)
    }
}

/// The hint for an action id from the global table.
pub fn hint_for(cx: &App, action: &str) -> Option<String> {
    cx.try_global::<Hints>()
        .and_then(|h| h.get(action).map(str::to_string))
}

pub fn bind(keymap: &Keymap, cx: &mut App) {
    let bindings = bindings_of(keymap, cx);
    cx.bind_keys(bindings);
}

/// The contexts the app's table binds a Fleet id in, its components' after
/// its own, each once: what a binding with no `weep.when` is heard in
/// (the Keymap tab's When column). Empty for an id WEEP lacks.
pub fn contexts_of(action: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for b in self::bindings(action)
        .into_iter()
        .chain(component_bindings(action))
    {
        if let Some(c) = b.context {
            if !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

/// The text a When cell shows for the contexts of [`contexts_of`], joined
/// by commas: a list, not a `weep.when`. An id heard in several of them
/// may do something different in each (`confirm`: the editor's new line,
/// a list's confirm, a button's press), which no one `weep.when` says.
pub fn contexts_text(contexts: &[&str]) -> String {
    contexts.join(", ")
}

/// Whether `when` is a gpui key context predicate (`Editor && !Popup`):
/// what the Keymap tab checks before writing a `weep.when`.
pub fn when_is_valid(when: &str) -> bool {
    KeyBindingContextPredicate::parse(when).is_ok()
}

/// What a binding binds: the table's (each of its contexts) and its
/// components', or, under a `weep.when`, the id's first action once in that
/// condition alone (an id the table lacks: its first component's action).
fn bound_for(action: &str, when: Option<&str>) -> Vec<(Box<dyn Action>, Option<String>)> {
    let mut own = self::bindings(action);
    // A pack's `<id>:<action>`, run by the workspace (`pack_host.rs`).
    if own.is_empty()
        && component_bindings(action).is_empty()
        && crate::pack_host::is_pack_action(action)
    {
        let id = action.to_string();
        own.push(Bound::new(
            crate::pack_host::RunPackAction { id },
            WORKSPACE,
        ));
    }
    match when {
        None => own
            .into_iter()
            .chain(component_bindings(action))
            .map(|b| (b.action, b.context.map(str::to_string)))
            .collect(),
        Some(w) => {
            let first = own
                .into_iter()
                .next()
                .or_else(|| component_bindings(action).into_iter().next());
            first
                .map(|b| vec![(b.action, Some(w.to_string()))])
                .unwrap_or_default()
        }
    }
}

/// The keymap's chords as gpui bindings, each marked as the keymap's.
fn bindings_of(keymap: &Keymap, cx: &App) -> Vec<KeyBinding> {
    let mut bindings = Vec::new();
    for r in keymap.resolved(Platform::current()) {
        for (action, context) in bound_for(&r.action, r.when.as_deref()) {
            // gpui's parser refuses a few spellings; a bad chord must not take the app down.
            match key_binding(&r.keystroke, action, context.as_deref(), cx) {
                Some(binding) => bindings.push(binding.with_meta(meta_of(r.source))),
                None => {
                    eprintln!(
                        "weep: cannot bind {:?} ({}{})",
                        r.chord,
                        r.action,
                        r.when
                            .as_deref()
                            .map(|w| format!(", weep.when {w:?}"))
                            .unwrap_or_default()
                    );
                    break;
                }
            }
        }
    }
    bindings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numpad_keys_as_fleets_keymap_tab_writes_them() {
        assert_eq!(
            presentable_on("ctrl-shift-numpaddivide", Platform::Linux),
            "Ctrl+Shift+Numpad /"
        );
        assert_eq!(
            presentable_on("numpadenter", Platform::Linux),
            "Numpad Enter"
        );
        assert_eq!(presentable_on("numpad7", Platform::Linux), "Numpad 7");
        assert_eq!(
            presentable_on("ctrl-pageup", Platform::Linux),
            "Ctrl+Page Up"
        );
        assert_eq!(
            presentable_on("ctrl-pagedown", Platform::Windows),
            "Ctrl+Page Down"
        );
    }

    #[test]
    fn titles() {
        assert_eq!(action_title("tabs/close-other-tabs"), "Close Other Tabs");
        assert_eq!(action_title("goto/file"), "Go to File");
        assert_eq!(action_title("editor/duplicate-line"), "Duplicate Line");
        assert_eq!(
            action_title("move-tab-to-next-split"),
            "Move Tab to Next Split"
        );
    }

    #[test]
    fn debugger_titles_as_fleet_lists_them() {
        // Batch 13: Go to Action for "breakpoint".
        assert_eq!(
            action_title("debug/toggle-enabled-breakpoint"),
            "Disable Breakpoint"
        );
        assert_eq!(action_title("debug/remove-breakpoint"), "Remove Breakpoint");
        assert_eq!(action_title("debug/toggle-breakpoint"), "Toggle Breakpoint");
        assert_eq!(
            action_title("debug/breakpoints/jump-to-tool"),
            "Jump to Breakpoints Tool"
        );
        assert_eq!(action_title("new-breakpoints-tool"), "New Breakpoints Tool");
        assert_eq!(action_title("debug/jump-to-tool"), "Jump to Debug Tool");
        assert_eq!(
            action_title("debug/console/jump-to-tool"),
            "Jump to Debugger Console Tool"
        );
        // No action is titled as a bare tool ("Breakpoints").
        for id in ACTION_IDS {
            assert_ne!(action_title(id), "Breakpoints", "{id}");
        }
        // DebugRestart is WEEP's own, not in the table.
        assert!(action_for("debug/restart").is_none());
    }

    /// M9 (`docs/rust-tools.md`, decision 1): an id Fleet lacks is WEEP's
    /// own under `weep/`; none of them is titled by its last segment alone.
    #[test]
    fn rust_tool_ids_are_fleets_or_weeps_own() {
        let own: Vec<&str> = ACTION_IDS
            .iter()
            .copied()
            .filter(|id| id.starts_with("weep/"))
            .collect();
        // M9's 21, M10's `weep/insert-live-template`, and the databases
        // pack's: 16 under `weep/database/` (and the revisit's step 12's 7:
        // the connection form, copy, paste, import) and 12 of the grid and CSV
        // (`weep/grid/`, `weep/csv/`), and the grid's editing's 9 (step 7);
        // M12: the Symbols tool's 2 switches (`weep/symbols-tree/`),
        // `weep/problems/jump-to-tool`, `weep/goto/git`, the TODO tool's 2,
        // `weep/recent-locations`, `weep/recent-changed-locations` and the
        // bookmarks' 4; the frame rate counter's toggle; the keyboard's 7
        // (the lightning, the workspace menu, the gear's settings menu,
        // Maximize Editor and a panel's tool tabs); Linux's desktop entry
        // (install and remove);
        // the tab row's menu's move and copy into a new window; vim mode's
        // vimrc, edited and reloaded; the gear's Configure Workspace...;
        // the Plugins tab's install.
        // The databases revisit's step 9: open-ddl and reveal; step 14,
        // `weep/database/mcp/write-config`.
        // Step 11: `weep/database/history`.
        // Step 12: the connection form's seven.
        // The databases revisit's step 13: the export menu and its four new
        // formats, a file's import from the tree and from the Database tool.
        // C and C++'s `weep/switch-source-header`.
        // A Markdown table's 17 (`weep/markdown/`, `editor/md_table.rs`).
        // A Markdown line's heading levels' 7 and the lists' 3
        // (`editor/md_select.rs`).
        // The Python console's send, interrupt and restart.
        // The databases' step 17: the grid's copy as Markdown and as INSERTs.
        // The C# and F# pack's rung 5: `weep/dotnet/restore`.
        // The C# and F# pack's rung 6: IL, decompiled C#, JSON's two and
        // the test jump; F# Interactive's 5, the packages' check and
        // tool, EF Core's 8 (`weep/dotnet/ef/`).
        // The bookmarks' leftovers: the chooser, the new list, and ten
        // digits' toggles and jumps.
        // The HTTP client's `weep/http/select-environment`.
        // Helix mode's config file, edited and reloaded.
        // Helix mode's second pass: `weep/smart/restart-servers`.
        // The databases' step 18: `weep/database/explain` and
        // `explain-analyze`.
        assert_eq!(own.len(), 187);
        assert!(is_editor_action("weep/switch-source-header"));
        for id in &own {
            assert!(action_for(id).is_some(), "{id}");
            assert_ne!(action_title(id), "Jump to Tool", "{id}");
        }
        // Fleet's own id for the assert diff.
        assert!(action_for("run/test/show-comparison-failure").is_some());
        assert_eq!(
            action_title("weep/tests/jump-to-tool"),
            "Jump to Tests Tool"
        );
        // The three that read the caret need an editor focused.
        assert!(is_editor_action("weep/call-hierarchy"));
        assert!(is_editor_action("weep/expand-macro"));
        assert!(is_editor_action("go-to-sub"));
        assert!(is_editor_action("go-to-super"));
        assert!(is_editor_action("weep/type-hierarchy"));
        assert!(!is_editor_action("weep/build/jump-to-tool"));
        assert!(is_editor_action("weep/toggle-bookmark"));
    }

    /// The bindings of WEEP's own actions under the bundled keymap with
    /// `preset` (Fleet's `intellij.json` or a part of it), per platform.
    fn intellij_own_bindings(preset: &str) -> Vec<(Platform, String, String)> {
        let mut out = Vec::new();
        for platform in [Platform::Linux, Platform::Windows, Platform::Mac] {
            let mut keymap = Keymap::parse(crate::assets::DEFAULT_KEYMAP).unwrap();
            let file = Keymap::parse(preset).unwrap();
            merge_preset(&mut keymap, "intellij", file, platform);
            for r in keymap.resolved(platform) {
                if r.action.starts_with("weep/") {
                    out.push((platform, r.chord, r.action));
                }
            }
        }
        out
    }

    /// What WEEP's own actions are bound to in the `intellij` preset, on
    /// each platform: the list before M12's two mechanisms became one.
    /// `breakpoint_moved`: the preset takes `debug/toggle-breakpoint` off
    /// Ctrl+9, as Fleet's own file does, which frees it for bookmark 9.
    fn intellij_own_expected(breakpoint_moved: bool) -> Vec<(Platform, String, String)> {
        let mut out = Vec::new();
        for (platform, maximize, ret, recent, toggle, tool, chooser) in [
            (
                Platform::Linux,
                "ctrl-shift-f12",
                "ctrl-return",
                "ctrl-shift-e",
                "f11",
                "shift-f11",
                "ctrl-f11",
            ),
            (
                Platform::Windows,
                "ctrl-shift-f12",
                "ctrl-return",
                "ctrl-shift-e",
                "f11",
                "shift-f11",
                "ctrl-f11",
            ),
            (
                Platform::Mac,
                "cmd-shift-f12",
                "cmd-return",
                "cmd-shift-e",
                "f3",
                "cmd-f3",
                "alt-f3",
            ),
        ] {
            let mut push = |chord: String, action: String| out.push((platform, chord, action));
            push(maximize.into(), "weep/maximize-editor".into());
            // Fleet's own keymap's, in a SQL file's editor: every preset.
            push(ret.to_string(), "weep/database/run".to_string());
            push(ret.into(), "weep/grid/submit".into());
            push("alt-insert".into(), "weep/grid/add-row".into());
            let modifier = if platform == Platform::Mac {
                "cmd"
            } else {
                "ctrl"
            };
            for key in ["delete", "backspace"] {
                push(format!("{modifier}-{key}"), "weep/grid/delete-rows".into());
            }
            // The bookmarks' digits, in the bundled keymap where Fleet's
            // leaves the chord free: not Ctrl+Shift+7 (`comment-line`) and
            // 0 (`zoom-in`), Ctrl+0 (`reset-zoom`) and 9 (the breakpoint's
            // toggle, which this part of the preset does not move); on
            // macOS, whose chords for those are Cmd's, not Ctrl+Shift+1
            // and 2 (the splits' focus).
            let (toggles, gotos) = if platform == Platform::Mac {
                ("34567890", "1234567890")
            } else {
                ("12345689", "12345678")
            };
            for d in toggles.chars() {
                push(
                    format!("ctrl-shift-digit{d}"),
                    format!("weep/bookmarks/toggle-{d}"),
                );
            }
            for d in gotos.chars() {
                push(format!("ctrl-digit{d}"), format!("weep/bookmarks/goto-{d}"));
            }
            for (chord, action) in [
                (recent, "weep/recent-locations"),
                (toggle, "weep/toggle-bookmark"),
                (tool, "weep/bookmarks/jump-to-tool"),
                (chooser, "weep/bookmarks/toggle-with-mnemonic"),
            ] {
                push(chord.to_string(), action.to_string());
            }
            if breakpoint_moved && platform != Platform::Mac {
                push("ctrl-digit9".into(), "weep/bookmarks/goto-9".into());
            }
        }
        out
    }

    /// M12: WEEP's own actions take IntelliJ's chords in the `intellij`
    /// preset (`intellij-weep.json`) where Fleet's `intellij.json` leaves
    /// them free, and the bindings that preset moves away go. The preset
    /// here is the part of Fleet's file that decides it: it moves Fleet's
    /// Ctrl+Shift+E, F11 and Shift+F11 elsewhere and binds Ctrl+Return.
    #[test]
    fn own_chords_go_where_the_intellij_preset_leaves_them_free() {
        let preset = r#"{"keymap": [
            {"key": "shift-f2", "action": "editor/go-to-previous-problem"},
            {"key": "f7", "action": "debug/step-into"},
            {"key": "shift-f8", "action": "debug/step-out"},
            {"mac": "cmd-return", "key": "ctrl-return", "action": "split-line"}
        ]}"#;
        assert_eq!(intellij_own_bindings(preset), intellij_own_expected(false));
        for platform in [Platform::Linux, Platform::Mac] {
            let mut keymap = Keymap::parse(crate::assets::DEFAULT_KEYMAP).unwrap();
            merge_preset(
                &mut keymap,
                "intellij",
                Keymap::parse(preset).unwrap(),
                platform,
            );
            let on = |chord: &str| -> Vec<String> {
                keymap
                    .resolved(platform)
                    .into_iter()
                    .filter(|r| r.chord == chord)
                    .map(|r| r.action)
                    .collect()
            };
            if platform == Platform::Mac {
                assert_eq!(on("cmd-shift-e"), ["weep/recent-locations"]);
                assert_eq!(on("f3"), ["weep/toggle-bookmark"]);
            } else {
                // Fleet's step into and out, moved by the preset, are gone.
                assert_eq!(on("ctrl-shift-e"), ["weep/recent-locations"]);
                assert_eq!(on("f11"), ["weep/toggle-bookmark"]);
                assert_eq!(on("shift-f11"), ["weep/bookmarks/jump-to-tool"]);
            }
        }
        // Fleet's own keymap takes none of them.
        let mut fleet = Keymap::parse(crate::assets::DEFAULT_KEYMAP).unwrap();
        let before = fleet.bindings.len();
        merge_preset(&mut fleet, "fleet", Keymap::default(), Platform::Linux);
        assert_eq!(fleet.bindings.len(), before);
    }

    /// The first action a chord runs where the context stack is `contexts`,
    /// with `user` as the user's keymap over `preset` as the `intellij` one,
    /// beside the terminal's own bindings, as the app binds them.
    fn heard(
        platform: Platform,
        preset: Option<&str>,
        user: &str,
        chord: &str,
        contexts: &[&str],
    ) -> Option<String> {
        let mut keymap = Keymap::parse(crate::assets::DEFAULT_KEYMAP).unwrap();
        if let Some(preset) = preset {
            let preset = Keymap::parse(preset).unwrap();
            merge_preset(&mut keymap, "intellij", preset, platform);
        }
        let user = Keymap::parse(user).unwrap();
        keymap.merge(user.with_source(weep_keymap::Source::User));
        // Bound here without an app: gpui's `KeyBinding::new` wants a
        // literal, and one action type stands for them all by its id.
        let chord: &'static str = chord.to_string().leak();
        let mut all: Vec<KeyBinding> = crate::terminal::own_chords()
            .into_iter()
            .filter(|(own, _)| own == chord)
            .map(|(_, meta)| {
                KeyBinding::new(chord, gpui::NoAction, Some("Terminal")).with_meta(meta)
            })
            .collect();
        for r in keymap.resolved(platform) {
            if r.keystroke != chord {
                continue;
            }
            for (_, context) in bound_for(&r.action, r.when.as_deref()) {
                let id = r.action.clone();
                let action = crate::pack_host::RunPackAction { id };
                let binding = KeyBinding::new(chord, action, context.as_deref());
                all.push(binding.with_meta(meta_of(r.source)));
            }
        }
        let stack: Vec<gpui::KeyContext> = contexts
            .iter()
            .map(|c| gpui::KeyContext::parse(c).unwrap())
            .collect();
        let typed = [gpui::Keystroke::parse(chord).unwrap()];
        let (found, _) = gpui::Keymap::new(all).bindings_for_input(&typed, &stack);
        let first = found.first()?.action().as_any();
        let first = first.downcast_ref::<crate::pack_host::RunPackAction>()?;
        Some(first.id.clone())
    }

    #[test]
    fn maximize_editor_works_in_the_workspace_and_find() {
        let id = "weep/maximize-editor";
        let map = Keymap::parse(crate::assets::DEFAULT_KEYMAP).unwrap();
        assert_eq!(action_title(id), "Maximize Editor / Restore Panels");
        for (platform, key, hint) in [
            (Platform::Windows, "ctrl-shift-f12", "Ctrl+Shift+F12"),
            (Platform::Linux, "ctrl-shift-f12", "Ctrl+Shift+F12"),
            (Platform::Mac, "cmd-shift-f12", "⇧⌘F12"),
        ] {
            for stack in [
                &["Workspace", "Editor"][..],
                &["Workspace", "DiffText"],
                &["Workspace", "FindQuery", "Input"],
                &["Workspace", "FileTree"],
                &["Workspace", "Terminal"],
            ] {
                let action = heard(platform, None, r#"{"keymap":[]}"#, key, stack);
                assert_eq!(action.as_deref(), Some(id), "{platform:?} {stack:?}");
            }
            let binding = map
                .resolved(platform)
                .into_iter()
                .find(|r| r.action == id)
                .unwrap();
            assert_eq!(presentable_on(&binding.chord, platform), hint);
        }
    }

    #[test]
    fn query_history_works_in_find_but_leaves_the_replace_field_alone() {
        for (key, action) in [
            ("alt-up", "go-to-prev-history-item"),
            ("alt-down", "go-to-next-history-item"),
        ] {
            let first =
                |stack: &[&str]| heard(Platform::Windows, None, r#"{"keymap":[]}"#, key, stack);
            for context in ["SearchTool List", "FindQuery"] {
                assert_eq!(
                    first(&["Workspace", context, "Input"]).as_deref(),
                    Some(action)
                );
            }
            assert_ne!(first(&["Workspace", "Input"]).as_deref(), Some(action));
        }
    }

    #[test]
    fn clipboard_shortcuts_follow_tree_focus_and_leave_the_rename_field_alone() {
        const NONE: &str = r#"{"keymap": []}"#;
        for platform in [Platform::Windows, Platform::Linux, Platform::Mac] {
            let modifier = if platform == Platform::Mac {
                "cmd"
            } else {
                "ctrl"
            };
            for (key, action) in [("x", "cut"), ("c", "copy"), ("v", "paste")] {
                let chord = format!("{modifier}-{key}");
                let first = |contexts: &[&str]| heard(platform, None, NONE, &chord, contexts);
                assert_eq!(first(&["Workspace", "FileTree"]).as_deref(), Some(action));
                assert_eq!(first(&["Workspace", "Editor"]).as_deref(), Some(action));
                assert_eq!(first(&["Workspace", "FileTree", "Input"]), None);
            }
        }
    }

    #[test]
    fn file_rename_and_delete_stop_at_a_focused_input() {
        const NONE: &str = r#"{"keymap": []}"#;
        for (platform, key, action) in [
            (Platform::Windows, "shift-delete", "files/delete"),
            (Platform::Linux, "shift-delete", "files/delete"),
            (Platform::Mac, "cmd-backspace", "files/delete"),
            (Platform::Windows, "f2", "files/rename"),
            (Platform::Linux, "f2", "files/rename"),
            (Platform::Mac, "ctrl-r", "files/rename"),
        ] {
            let first = |contexts: &[&str]| heard(platform, None, NONE, key, contexts);
            assert_eq!(first(&["Workspace", "FileTree"]).as_deref(), Some(action));
            assert_eq!(first(&["Workspace", "FileTree", "Input"]), None);
            assert_eq!(first(&["Workspace", "BookmarksTool List", "Input"]), None);
            assert_eq!(first(&["Workspace", "Input Multiline"]), None);
        }
    }

    /// A focused terminal's program gets every Ctrl+digit the terminal
    /// encodes: the bookmarks' jumps, bound in the whole workspace, are
    /// heard everywhere else.
    #[test]
    fn a_terminal_keeps_the_ctrl_digits_it_sends() {
        const NONE: &str = r#"{"keymap": []}"#;
        let terminal = ["Workspace", "Terminal"];
        let editor = ["Workspace", "Editor"];
        let goto = |d: char| Some(format!("weep/bookmarks/goto-{d}"));
        for platform in [Platform::Linux, Platform::Windows, Platform::Mac] {
            for d in '1'..='8' {
                let chord = format!("ctrl-{d}");
                let on = |contexts: &[&str]| heard(platform, None, NONE, &chord, contexts);
                assert_eq!(on(&editor), goto(d), "{platform:?} {chord}");
                let sent = ('2'..='8').contains(&d);
                let expected = if sent { None } else { goto(d) };
                assert_eq!(on(&terminal), expected, "{platform:?} {chord}");
            }
        }
        // A preset's chord is no more the user's word than the bundled one's.
        let preset = r#"{"keymap": [
            {"key": "ctrl-digit4", "action": "goto/file"},
            {"key": "ctrl-f8", "action": "debug/toggle-breakpoint"}
        ]}"#;
        let linux = |user: &str, chord: &str, contexts: &[&str]| {
            heard(Platform::Linux, Some(preset), user, chord, contexts)
        };
        assert!(linux(NONE, "ctrl-4", &editor).is_some());
        assert_eq!(linux(NONE, "ctrl-4", &terminal), None);
        assert_eq!(linux(NONE, "ctrl-9", &terminal), goto('9'));
        // What the user's own keymap binds is meant, in the terminal too; a
        // `weep.when` and a removal say where not.
        let user = r#"{"keymap": [
            {"key": "ctrl-digit3", "action": "weep/bookmarks/goto-3"},
            {"key": "ctrl-digit5", "action": "weep/bookmarks/goto-1",
             "weep.when": "Workspace && !Terminal"},
            {"key": "ctrl-digit6", "action": "-weep/bookmarks/goto-6"}
        ]}"#;
        assert_eq!(linux(user, "ctrl-3", &terminal), goto('3'));
        assert_eq!(linux(user, "ctrl-2", &terminal), None);
        assert_eq!(linux(user, "ctrl-6", &terminal), None);
        assert_eq!(linux(user, "ctrl-6", &editor), None);
    }

    /// The same list against Fleet's own `intellij.json`, which is not in
    /// the repository: `WEEP_FLEET_KEYMAPS` names its folder, else
    /// `tools/fleet-probe/out/keymaps` (the inventory script's output).
    #[test]
    fn own_chords_in_fleets_intellij_preset() {
        let dir = std::env::var("WEEP_FLEET_KEYMAPS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../tools/fleet-probe/out/keymaps")
            });
        let Ok(text) = std::fs::read_to_string(dir.join("intellij.json")) else {
            eprintln!("skipped: no intellij.json in {}", dir.display());
            return;
        };
        assert_eq!(intellij_own_bindings(&text), intellij_own_expected(true));
    }

    #[test]
    fn escape_reaches_the_grid_before_the_workspace() {
        let grid = &["Workspace", "GridPage", "DataGrid"];
        for platform in [Platform::Mac, Platform::Windows, Platform::Linux] {
            let first = |stack: &[&str]| heard(platform, None, r#"{"keymap":[]}"#, "escape", stack);
            assert_eq!(first(grid).as_deref(), Some("cancel"));
            assert_eq!(first(&["Workspace"]).as_deref(), Some("focus-editor"));
        }
    }

    #[test]
    fn grid_buttons_use_the_shortcuts_heard_in_the_grid() {
        let grid = &["Workspace", "GridPage", "DataGrid"];
        let map = Keymap::parse(crate::assets::DEFAULT_KEYMAP).unwrap();
        for (platform, submit, add, delete) in [
            (Platform::Mac, "⌘↩", "⌥Insert", "⌘⌦"),
            (Platform::Windows, "Ctrl+Enter", "Alt+Insert", "Ctrl+Delete"),
            (Platform::Linux, "Ctrl+Enter", "Alt+Insert", "Ctrl+Delete"),
        ] {
            let keys = map.resolved(platform);
            for (action, hint) in [
                ("weep/grid/submit", submit),
                ("weep/grid/add-row", add),
                ("weep/grid/delete-rows", delete),
            ] {
                let binding = keys.iter().find(|r| r.action == action).unwrap();
                assert_eq!(presentable_on(&binding.chord, platform), hint);
                let first = heard(platform, None, r#"{"keymap":[]}"#, &binding.keystroke, grid);
                assert_eq!(first.as_deref(), Some(action));
                assert_eq!(contexts_of(action), ["DataGrid"]);
            }
        }
    }

    #[test]
    fn grid_hints_follow_removal_and_reassignment() {
        let submit = "weep/grid/submit";
        let mut keys = Keymap::parse(crate::assets::DEFAULT_KEYMAP).unwrap();
        assert!(Hints::from_keymap(&keys).get(submit).is_some());
        let remove = r#"{"keymap": [
            {"mac": "cmd-return", "key": "ctrl-return", "action": "-weep/grid/submit"}
        ]}"#;
        keys.merge(Keymap::parse(remove).unwrap());
        assert_eq!(Hints::from_keymap(&keys).get(submit), None);
        let reassign = r#"{"keymap": [{"key": "f8", "action": "weep/grid/submit"}]}"#;
        keys.merge(Keymap::parse(reassign).unwrap());
        assert_eq!(Hints::from_keymap(&keys).get(submit), Some("F8"));
    }

    #[test]
    fn chords_per_platform() {
        assert_eq!(
            presentable_on("ctrl-shift-f", Platform::Windows),
            "Ctrl+Shift+F"
        );
        assert_eq!(
            presentable_on("ctrl-shift-g ctrl-shift-a", Platform::Linux),
            "Ctrl+Shift+G Ctrl+Shift+A"
        );
        assert_eq!(presentable_on("alt-digit1", Platform::Windows), "Alt+1");
        assert_eq!(
            presentable_on("shift-alt-return", Platform::Linux),
            "Alt+Shift+Enter"
        );
        // The keys' own characters, as Fleet's terminal menu showed them
        // (WEEP's said "Ctrl+Shift+Graveaccent" on the screen).
        let linux = |chord| presentable_on(chord, Platform::Linux);
        assert_eq!(linux("ctrl-shift-graveaccent"), "Ctrl+Shift+`");
        assert_eq!(linux("ctrl-period"), "Ctrl+.");
        assert_eq!(linux("ctrl-equalssign"), "Ctrl+=");
        assert_eq!(linux("ctrl-minus"), "Ctrl+-");
        assert_eq!(presentable_on("cmd-n", Platform::Mac), "⌘N");
        assert_eq!(presentable_on("shift-cmd-f", Platform::Mac), "⇧⌘F");
        assert_eq!(
            presentable_on("cmd-alt-ctrl-shift-l", Platform::Mac),
            "⌃⌥⇧⌘L"
        );
        assert_eq!(presentable_on("cmd-comma", Platform::Mac), "⌘,");
        assert_eq!(presentable_on("cmd-digit1", Platform::Mac), "⌘1");
        assert_eq!(presentable_on("alt-up", Platform::Mac), "⌥↑");
        assert_eq!(presentable_on("cmd-minus", Platform::Mac), "⌘-");
        assert_eq!(presentable_on("cmd--", Platform::Mac), "⌘-");
        assert_eq!(presentable_on("f4", Platform::Mac), "F4");
        assert_eq!(presentable_on("cmd-k cmd-s", Platform::Mac), "⌘K ⌘S");
        // The Run & Debug popup's buttons (batch 13: "Run ↩", "Debug ⌥↩").
        assert_eq!(presentable_on("enter", Platform::Mac), "↩");
        assert_eq!(presentable_on("alt-enter", Platform::Mac), "⌥↩");
    }

    /// M5: the terminal's Find row is Fleet's `find` (batch 9's menu shows
    /// "Find Ctrl+F"); on a Mac it is Cmd+F, so Ctrl+F stays the shell's.
    #[test]
    fn terminal_find_is_fleets_find() {
        assert_eq!(action_title("find"), "Find");
        let keymap = Keymap::parse(crate::assets::DEFAULT_KEYMAP).unwrap();
        let chords = |platform| -> Vec<String> {
            keymap
                .resolved(platform)
                .into_iter()
                .filter(|r| r.action == "find")
                .map(|r| r.keystroke)
                .collect()
        };
        assert_eq!(chords(Platform::Linux), vec!["ctrl-f"]);
        assert_eq!(chords(Platform::Windows), vec!["ctrl-f"]);
        assert_eq!(chords(Platform::Mac), vec!["cmd-f"]);
        assert_eq!(contexts_of("find"), ["Workspace", "StartPage"]);
    }

    #[test]
    fn the_start_page_uses_workspace_shortcuts_for_its_actions() {
        for id in ["open", "new-file", "close-window"] {
            assert_eq!(contexts_of(id), ["Workspace", "StartPage"]);
        }
    }

    /// The keyboard navigation lane's ids, with Fleet's chords per platform
    /// (`fleet.json`): the line-edge deletes on macOS alone, the symbol moves
    /// with Shift on macOS, the compact folders' Alt+arrows everywhere.
    #[test]
    fn keyboard_lane_chords_are_fleets() {
        let keymap = Keymap::parse(crate::assets::DEFAULT_KEYMAP).unwrap();
        let chords = |platform, id: &str| -> Vec<String> {
            keymap
                .resolved(platform)
                .into_iter()
                .filter(|r| r.action == id)
                .map(|r| r.keystroke)
                .collect()
        };
        let back = "editor/delete-backward-until-start-of-line";
        let forward = "editor/delete-forward-until-end-of-line";
        assert!(chords(Platform::Linux, back).is_empty());
        assert!(chords(Platform::Windows, forward).is_empty());
        assert_eq!(chords(Platform::Mac, back), vec!["cmd-backspace"]);
        assert_eq!(chords(Platform::Mac, forward), vec!["cmd-delete", "ctrl-k"]);
        let next = "editor/move-caret-to-next-symbol";
        let previous = "editor/move-caret-to-previous-symbol";
        assert_eq!(chords(Platform::Linux, next), vec!["ctrl-down"]);
        assert_eq!(chords(Platform::Windows, previous), vec!["ctrl-up"]);
        assert_eq!(chords(Platform::Mac, next), vec!["ctrl-shift-down"]);
        for platform in [Platform::Linux, Platform::Windows, Platform::Mac] {
            assert_eq!(
                chords(platform, "files/next-compact-folder"),
                vec!["alt-right"]
            );
            assert_eq!(
                chords(platform, "files/previous-compact-folder"),
                vec!["alt-left"]
            );
            assert_eq!(chords(platform, "remove-tab"), vec!["shift-tab"]);
        }
        for id in [back, forward, next, previous, "remove-tab"] {
            assert!(action_for(id).is_some(), "{id}");
            assert!(is_editor_action(id), "{id}");
        }
        // The tree's own context, which gpui tries before the workspace's
        // `back` and `forward` on the same chords.
        assert_eq!(bindings("files/previous-compact-folder").len(), 1);
        assert!(!is_editor_action("files/next-compact-folder"));
    }

    /// The keyboard probe: Fleet's Space is `select` and `toggle`, Enter
    /// `confirm`, Ctrl+Enter `confirm-dialog` and `open-in-tab`, F4 and
    /// Ctrl+Down `navigate/edit`, Tab `focus-next`; the bundled keymap
    /// carries them with Fleet's chords, and each binds in the components
    /// that read it (a list, a focused stop, a dialog, the workspace).
    #[test]
    fn components_read_fleets_shared_chords() {
        let keymap = Keymap::parse(crate::assets::DEFAULT_KEYMAP).unwrap();
        let chords = |action: &str| -> Vec<String> {
            keymap
                .resolved(Platform::Linux)
                .into_iter()
                .filter(|r| r.action == action)
                .map(|r| r.keystroke)
                .collect()
        };
        assert_eq!(chords("select"), ["space"]);
        assert_eq!(chords("toggle"), ["space"]);
        assert!(chords("navigate/edit").contains(&"f4".to_string()));
        assert!(chords("navigate/edit").contains(&"ctrl-down".to_string()));
        assert!(chords("confirm-dialog").contains(&"ctrl-enter".to_string()));
        assert!(chords("open-in-tab").contains(&"ctrl-enter".to_string()));
        assert_eq!(contexts_of("open-in-tab"), ["List", "TextSearchPopup"]);
        assert!(chords("alternative-confirm").contains(&"shift-enter".to_string()));
        assert_eq!(chords("focus-next"), ["tab"]);
        assert_eq!(chords("focus-prev"), ["shift-tab"]);
        // A list and a focused stop both read Space and Enter.
        assert_eq!(component_bindings("select").len(), 2);
        assert_eq!(component_bindings("toggle").len(), 2);
        assert_eq!(component_bindings("confirm").len(), 2);
        assert_eq!(component_bindings("navigate/edit").len(), 1);
        assert_eq!(component_bindings("confirm-dialog").len(), 1);
        assert!(component_bindings("save-file").is_empty());
        // None of them is a command the Goto panel offers.
        for id in [
            "select",
            "toggle",
            "focus-next",
            "navigate/edit",
            "confirm-dialog",
        ] {
            assert!(!ACTION_IDS.contains(&id), "{id}");
        }
    }

    #[test]
    fn table_is_consistent() {
        for id in ACTION_IDS {
            assert!(action_for(id).is_some(), "{id}");
        }
        assert!(is_editor_action("copy"));
        assert!(!is_editor_action("save-file"));
        // M8: one id in two contexts binds twice.
        assert_eq!(bindings("debug/toggle-enabled-breakpoint").len(), 2);
        assert!(is_editor_action("debug/toggle-breakpoint"));
        assert!(bindings("ai/terminal-fix-command").is_empty());
    }

    /// The C# and F# pack's rung 5 (rule 1): Fleet's ids for its solution
    /// tool are spellings of the build tool's tool's, its builds actions
    /// of their own with the solution tree's twins as spellings.
    #[test]
    fn fleets_solution_ids_bind() {
        assert_eq!(
            aliases_of("weep/build/jump-to-tool"),
            [
                "weep/cargo/jump-to-tool",
                "dotnet/solution/jump-to-tool",
                "dotnet/solution/new-tool"
            ]
        );
        let jump = action_for("weep/build/jump-to-tool").unwrap();
        assert!(action_for("dotnet/solution/jump-to-tool")
            .unwrap()
            .partial_eq(&*jump));
        for (id, twin) in [
            (
                "dotnet/solution/build-solution",
                "dotnet/solution-tree/build-solution",
            ),
            (
                "dotnet/solution/rebuild-solution",
                "dotnet/solution-tree/rebuild-solution",
            ),
            (
                "dotnet/solution/clean-up-solution",
                "dotnet/solution-tree/clean-up-solution",
            ),
            (
                "dotnet/solution/build-project",
                "dotnet/solution-tree/build-project",
            ),
        ] {
            assert!(
                ACTION_IDS.contains(&id) && !ACTION_IDS.contains(&twin),
                "{id}"
            );
            assert_eq!(aliases_of(id), [twin]);
            assert!(action_for(twin)
                .unwrap()
                .partial_eq(&*action_for(id).unwrap()));
            assert_ne!(action_title(id), "Jump to Tool", "{id}");
        }
        for id in [
            "dotnet/open-solution",
            "dotnet/set-solution",
            "dotnet/close-active-solution",
            "weep/dotnet/restore",
        ] {
            assert!(ACTION_IDS.contains(&id) && !is_editor_action(id), "{id}");
        }
        // What WEEP does not do stays unbound, never renamed.
        for id in ["dotnet/solution/new-project", "dotnet/reset-build-tools"] {
            assert!(bindings(id).is_empty(), "{id}");
        }
    }

    /// 2026-12-09: the build tool's tool's ids are `weep/build/*`, Goto
    /// lists them alone; a user's keymap naming the old `weep/cargo/*`
    /// still binds the same action, its chord shown beside the new id.
    #[test]
    fn the_old_build_tool_ids_are_aliases() {
        for (new, old) in [
            ("weep/build/jump-to-tool", "weep/cargo/jump-to-tool"),
            ("weep/build/refresh", "weep/cargo/refresh"),
        ] {
            assert!(ACTION_IDS.contains(&new), "{new}");
            assert!(!ACTION_IDS.contains(&old), "{old}");
            assert_eq!(aliases_of(new).first(), Some(&old));
            let (a, b) = (action_for(new).unwrap(), action_for(old).unwrap());
            assert!(a.partial_eq(&*b), "{old}");
            let bound = bindings(old);
            assert_eq!(bound.len(), 1);
            assert!(bound[0].action().partial_eq(&*a), "{old}");
            assert!(!is_editor_action(old));
        }
        assert_eq!(
            action_title("weep/build/jump-to-tool"),
            "Jump to Cargo Tool"
        );
        assert_eq!(action_title("weep/build/refresh"), "Refresh Cargo Projects");
        let mut keymap = Keymap::parse(crate::assets::DEFAULT_KEYMAP).unwrap();
        keymap.merge(
            Keymap::parse(
                r#"{"keymap": [{"key": "ctrl-alt-shift-9", "action": "weep/cargo/refresh"}]}"#,
            )
            .unwrap(),
        );
        let hints = Hints::from_keymap(&keymap);
        assert_eq!(
            hints.get("weep/build/refresh"),
            hints.get("weep/cargo/refresh")
        );
        assert!(hints.get("weep/build/refresh").is_some());
        assert!(hints.get("weep/build/jump-to-tool").is_none());
    }

    #[test]
    fn complete_statement_wins_its_chord_in_the_editor() {
        // Fleet binds Ctrl+Shift+Enter to `complete-statement` and to
        // `insert-newline-character`; gpui lets the later binding win, so
        // the bundled file lists `complete-statement` after.
        let keymap = Keymap::parse(crate::assets::DEFAULT_KEYMAP).unwrap();
        for (platform, chord) in [
            (Platform::Linux, "ctrl-shift-return"),
            (Platform::Mac, "cmd-shift-return"),
        ] {
            let last = keymap
                .resolved(platform)
                .into_iter()
                .rfind(|r| r.chord == chord)
                .map(|r| r.action);
            assert_eq!(last.as_deref(), Some("complete-statement"), "{platform:?}");
        }
        assert!(is_editor_action("complete-statement"));
    }

    /// M12: WEEP's own chords for the `intellij` preset name only WEEP's
    /// own actions, each one WEEP answers to; Fleet's preset gets none.
    #[test]
    fn preset_extras_bind_only_weeps_own_actions() {
        assert!(crate::assets::preset_extras("fleet").is_none());
        let extra = Keymap::parse(crate::assets::preset_extras("intellij").unwrap()).unwrap();
        let resolved = extra.resolved(Platform::Linux);
        assert!(!resolved.is_empty());
        for r in &resolved {
            assert!(r.action.starts_with("weep/"), "{}", r.action);
            assert!(action_for(&r.action).is_some(), "{}", r.action);
        }
        let chord = |platform, action: &str| {
            extra
                .resolved(platform)
                .into_iter()
                .find(|r| r.action == action)
                .map(|r| r.chord)
        };
        assert_eq!(
            chord(Platform::Linux, "weep/toggle-bookmark").as_deref(),
            Some("f11")
        );
        assert_eq!(
            chord(Platform::Mac, "weep/toggle-bookmark").as_deref(),
            Some("f3")
        );
        assert_eq!(
            chord(Platform::Linux, "weep/bookmarks/jump-to-tool").as_deref(),
            Some("shift-f11")
        );
    }

    #[test]
    fn a_when_binds_the_first_action_once_in_its_condition_alone() {
        // `confirm` is the editor's Enter, then a list's and a button's.
        assert_eq!(
            contexts_of("confirm"),
            ["Editor", crate::list::CONTEXT, crate::focus_cycle::STOP]
        );
        assert_eq!(contexts_of("save-file"), ["Workspace"]);
        assert!(contexts_of("no-such-id").is_empty());
        assert_eq!(
            contexts_text(&["Editor", "BreakpointsTool"]),
            "Editor, BreakpointsTool"
        );
        let plain = bound_for("confirm", None);
        assert_eq!(plain.len(), 3);
        let when = bound_for("confirm", Some("FileTree && !Popup"));
        assert_eq!(when.len(), 1);
        assert_eq!(when[0].1.as_deref(), Some("FileTree && !Popup"));
        assert_eq!(when[0].0.name(), plain[0].0.name());
        assert!(bound_for("no-such-id", Some("Editor")).is_empty());
        assert!(when_is_valid("Editor && !(Popup || Terminal)"));
        assert!(when_is_valid("Workspace > FileTree"));
        assert!(!when_is_valid("Editor &&"));
    }
}
