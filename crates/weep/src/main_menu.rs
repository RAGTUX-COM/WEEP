//! The main menu's rows (the toolbar's ☰ and macOS's menu bar) as plain
//! data: Fleet 1.48.261's nine submenus as measured on Linux (the menu
//! lanes' probe, 2026-12-18), its labels, order, separators and nested
//! submenus, each row live or greyed as Fleet's is in the state the menu
//! opens in. `Workspace::main_menu` (`workspace/workbench.rs`) reads the
//! state and turns the rows into menu entries.
//!
//! Greyed as Fleet's: the rows that act in an editor while no editor has
//! the focus; New Folder... while one has it, Hide Active Panel while the
//! focus is in one; and by what there is: Undo and Redo, Paste from
//! History..., the splits, the runs, a debug session, the recents, a Git
//! remote.
//!
//! Shown greyed, not built in WEEP: Add Folder to Workspace..., Extract
//! Variable, Extract Method, Inline, Expression Type, Run Current File,
//! Distraction Free Mode, Add Previous Occurrence to Selection, Unselect
//! Occurrences.
//!
//! Left out, outside WEEP's scope (remote and shared workspaces, Fleet's AI
//! and its account, plugins, the IDE backends' tools, JetBrains' support):
//! File › Settings › Keyboard Shortcuts PDF, File › Connect
//! To › and Collaboration ›, Code › AI Actions ›, View's AI Assistant,
//! Docker and Solution rows, and Help's Check for Updates, Ask AI...,
//! Keyboard Shortcuts PDF, Diagnostic Tools ›, Contact Support... and Send
//! Feedback.... A group they leave empty loses its separator.
//!
//! WEEP's rows Fleet's menu lacks (Save All, Quit, Edit Settings File, Edit
//! Keymap File, Recent Workspaces, Select All, Change Line Endings, Toggle
//! Hidden Files, Go to Tool, the terminal's rows, Notifications) stay with
//! their chords and in Go to Action; on macOS the application menu has
//! Settings... and Quit WEEP (`app_menu` in `main.rs`).

use crate::actions::*;
use crate::layout::{Layout, Recent};
use crate::workspace::PanelCommand;
use gpui::{App, Window};

/// Where Help › Documentation and Report Issue... go.
pub const DOCUMENTATION_URL: &str = "https://weep.cc";
pub const REPORT_ISSUE_URL: &str = "https://github.com/RAGTUX-COM/WEEP/issues/new";

/// How long a Window menu row grows, in characters, before its workspace's
/// name is cut in the middle. Fleet cuts the whole row to a width (about 326
/// px of text): "main.rs — probe-fixture-...ly-long-workspace-name" and
/// "Files — probe-fixture-wit...ly-long-workspace-name", the name's end kept
/// at 22 characters (`WINDOW_NAME_TAIL`) and its start taking what the row
/// leaves (the menu lanes' probe and the verification pass). Counted in
/// characters, an estimate: the second row comes out one short.
pub const WINDOW_ROW_KEEP: usize = 49;
pub const WINDOW_NAME_TAIL: usize = 22;

/// What the rows' greying reads.
#[derive(Clone, Debug, Default)]
pub struct MenuState {
    /// An editor has the keyboard focus. None where that is not known (the
    /// macOS menu bar, set as a window activates): no row greys by it, and
    /// the system greys a row nothing in the focus answers.
    pub editor: Option<bool>,
    /// The focused editor's document can undo, and redo.
    pub can_undo: bool,
    pub can_redo: bool,
    /// Whether the focused editor soft-wraps; None without one.
    pub soft_wrap: Option<bool>,
    pub panel_command: Option<PanelCommand>,
    /// Paste from History... has something to paste.
    pub paste_history: bool,
    /// The editor area is split (Unsplit), and in three or more (Unsplit
    /// All: grey with two in Fleet, live from three, the verification pass).
    pub split: bool,
    pub splits: bool,
    /// Something was run (Rerun), and something runs (Stop).
    pub ran: bool,
    pub running: bool,
    /// A debug session is live.
    pub debugging: bool,
    pub git: GitState,
    /// Open Recent's rows.
    pub recents: Vec<Recent>,
    /// The Window menu's rows, one per open window, in their order.
    pub windows: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GitState {
    /// The workspace is in a repository.
    pub repo: bool,
    /// The active editor has a text file in this repository.
    pub comparable_file: bool,
    /// The Git tool has something to push.
    pub can_push: bool,
    /// The repository has a remote.
    pub remote: bool,
}

impl MenuState {
    pub fn maximize_editor(&self) -> Row {
        let label = match self.panel_command {
            Some(PanelCommand::Restore) => "Restore Panels",
            _ => "Maximize Editor",
        };
        row(
            label,
            "weep/maximize-editor",
            self.panel_command.is_some() || self.editor.is_none(),
        )
    }

    /// Rows that act in an editor are live.
    fn editor_rows(&self) -> bool {
        self.editor != Some(false)
    }
}

#[derive(Clone, Debug)]
pub enum Row {
    /// A row for an action id, under its label.
    Action {
        label: String,
        id: &'static str,
        live: bool,
    },
    /// A greyed row WEEP has nothing behind.
    Off(&'static str),
    Separator,
    Submenu(&'static str, Vec<Row>),
    /// Open Recent's row for `MenuState::recents[i]`.
    Recent(usize),
    /// The Window menu's row for `MenuState::windows[i]`.
    Window(usize),
}

/// The chord Fleet's menu prints on a row WEEP shows greyed and has
/// nothing behind (Fleet's Linux and Windows keymap: Refactor's rows and
/// Unselect Occurrences, the verification pass); WEEP binds none of them.
pub fn off_chord(label: &str) -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        return None;
    }
    match label {
        "Extract Variable" => Some("Alt+Shift+V"),
        "Extract Method" => Some("Alt+Shift+M"),
        "Inline" => Some("Alt+Shift+N"),
        "Unselect Occurrences" => Some("Escape"),
        _ => None,
    }
}

fn row(label: &str, id: &'static str, live: bool) -> Row {
    Row::Action {
        label: label.to_string(),
        id,
        live,
    }
}

/// Live rows, `"-"` a separator, `"Label=id"` a row.
fn live(specs: &[&'static str]) -> Vec<Row> {
    given(specs, true)
}

/// The same, each row live only while `on`.
fn given(specs: &[&'static str], on: bool) -> Vec<Row> {
    specs
        .iter()
        .map(|spec| match spec.split_once('=') {
            Some((label, id)) => row(label, id, on),
            None => Row::Separator,
        })
        .collect()
}

/// The nine submenus.
pub fn rows(s: &MenuState) -> Vec<Row> {
    vec![
        Row::Submenu("File", file(s)),
        Row::Submenu("Edit", edit(s)),
        Row::Submenu("View", view(s)),
        Row::Submenu("Goto", goto(s)),
        Row::Submenu("Code", code(s)),
        Row::Submenu("Run", run(s)),
        Row::Submenu("Git", git(s)),
        Row::Submenu("Window", window(s)),
        Row::Submenu("Help", help()),
    ]
}

fn file(s: &MenuState) -> Vec<Row> {
    let ed = s.editor_rows();
    let mut recent: Vec<Row> = (0..s.recents.len()).map(Row::Recent).collect();
    if !recent.is_empty() {
        recent.push(Row::Separator);
    }
    recent.push(row("Clear Menu", "clear-recents", !s.recents.is_empty()));
    let mut rows = vec![Row::Submenu(
        "Settings",
        live(&[
            "Settings...=open-settings",
            "Select Keymap...=select-keymap",
            "Edit Keymap...=open-keymap",
            "Plugins...=open-plugins",
        ]),
    )];
    rows.extend(live(&["-", "New File...=new-file"]));
    rows.push(row(
        "New Folder...",
        "files/new-folder",
        s.editor != Some(true),
    ));
    rows.extend(live(&["New Window=new-workspace", "-", "Open...=open"]));
    rows.push(Row::Submenu("Open Recent", recent));
    // Not built: a second root in one workspace.
    rows.push(Row::Off("Add Folder to Workspace..."));
    rows.push(Row::Separator);
    rows.extend(given(
        &["Save File=save-file", "Save As...=save-file-as"],
        ed,
    ));
    rows.extend(live(&[
        "-",
        "Close Tab=close-tab",
        "Close Window=close-window",
    ]));
    rows
}

fn edit(s: &MenuState) -> Vec<Row> {
    let ed = s.editor_rows();
    let mut rows = vec![
        row("Undo", "undo", s.can_undo),
        row("Redo", "redo", s.can_redo),
    ];
    rows.extend(live(&["-", "Cut=cut", "Copy=copy", "Paste=paste"]));
    rows.push(row(
        "Paste from History...",
        "editor/paste-from-history",
        s.paste_history,
    ));
    rows.push(Row::Separator);
    rows.extend(given(&["Find=find", "Replace=replace"], ed));
    rows.extend(live(&[
        "-",
        "Find in Files...=find-in-path",
        "Replace in Files...=replace-in-path",
        "-",
    ]));
    rows.push(Row::Submenu(
        "Line",
        given(
            &[
                "Indent=tab",
                "Unindent=remove-tab",
                "-",
                "Move Line Up=move-line-up",
                "Move Line Down=move-line-down",
                "-",
                "Duplicate Line=editor/duplicate-line",
                "Join Lines=join-lines",
                "Delete Line=editor/delete-line",
            ],
            ed,
        ),
    ));
    rows.push(Row::Submenu(
        "Comment",
        given(&["Toggle Line Comment=comment-line"], ed),
    ));
    let mut selection = given(
        &[
            "Expand Selection=expand-selection",
            "Shrink Selection=shrink-selection",
            "-",
            "Select All Occurrences=select-all-occurrences",
            "Add Next Occurrence to Selection=select-next-occurrence",
        ],
        ed,
    );
    // Not built: Fleet's ids for these two are unknown (WEEP's
    // `unselect-occurrence` is Fleet's "Remove Previous Occurrence").
    selection.push(Row::Off("Add Previous Occurrence to Selection"));
    selection.push(Row::Off("Unselect Occurrences"));
    rows.push(Row::Submenu("Selection", selection));
    rows.push(Row::Submenu(
        "Multiple Carets",
        given(
            &[
                "Add Caret Above=editor/add-caret-above",
                "Add Caret Below=editor/add-caret-below",
                "Add Carets to Ends of Selected Lines=editor/add-carets-to-ends-of-selected-lines",
            ],
            ed,
        ),
    ));
    rows
}

fn view(s: &MenuState) -> Vec<Row> {
    let ed = s.editor_rows();
    let mut rows = live(&[
        "Tools...=goto/tool",
        "-",
        "Breakpoints=debug/breakpoints/jump-to-tool",
        "Debug=debug/jump-to-tool",
        "Debugger Console=debug/console/jump-to-tool",
        "Files=files/jump-to-tool",
        "Git=git/commit/jump-to-tool",
        "History=git/history/jump-to-tool",
        "Search=search/jump-to-tool",
        "Symbols=jump-to-symbols-tree-tool",
        "Terminal=terminal/jump-to-tool",
        "-",
    ]);
    let mut panels = live(&[
        "Left Panel=toggle-left-panel",
        "Bottom Panel=toggle-bottom-panel",
        "Right Panel=toggle-right-panel",
        "-",
    ]);
    panels.push(row(
        "Hide Active Panel",
        "hide-active-panel",
        s.editor != Some(true),
    ));
    panels.extend(live(&["Hide All Panels=hide-all-panels"]));
    panels.push(s.maximize_editor());
    rows.push(Row::Submenu("Side Panels", panels));
    rows.push(Row::Separator);
    let mut layout = given(&["Unsplit=unsplit"], s.split);
    layout.extend(given(&["Unsplit All=unsplit-all"], s.splits));
    layout.push(row("Split Right", "split-right", ed));
    layout.extend(live(&["Split Down=split-down"]));
    rows.push(Row::Submenu("Layout", layout));
    rows.extend(live(&["-", "Color Theme...=select-theme"]));
    // Not built: Fleet's distraction free mode.
    rows.push(Row::Off("Distraction Free Mode"));
    rows.extend(live(&["Full Screen=toggle-full-screen"]));
    rows.push(Row::Submenu(
        "Zoom",
        live(&[
            "Reset Zoom=reset-zoom",
            "Zoom In=zoom-in",
            "Zoom Out=zoom-out",
        ]),
    ));
    rows.push(Row::Separator);
    rows.push(row(
        soft_wrap_label(s.soft_wrap),
        "toggle-soft-wrap",
        ed && (s.soft_wrap.is_some() || s.editor.is_none()),
    ));
    rows
}

/// The soft wrap row's words by the focused editor's wrap (Fleet's three).
pub fn soft_wrap_label(wraps: Option<bool>) -> &'static str {
    match wraps {
        Some(false) => "Enable Soft Wraps in Current Editor",
        Some(true) => "Disable Soft Wraps in Current Editor",
        None => "Toggle Soft Wraps in Current Editor",
    }
}

fn goto(s: &MenuState) -> Vec<Row> {
    let mut rows = live(&[
        "Back=back",
        "Forward=forward",
        "-",
        "Previous Tab=prev-tab",
        "Next Tab=next-tab",
        "-",
        "Action...=goto/action",
        "-",
        "All...=goto/everything",
        "File...=goto/file",
        "Symbol...=goto/symbol",
        "Symbol in File...=show-file-symbols",
        "Line...=goto/line",
        "-",
    ]);
    rows.extend(given(
        &[
            "Usages=find-usages",
            "Definition=go-to-declaration",
            "Type Definition=go-to-type-declaration",
            "Implementations=go-to-sub",
            "Super Symbols=go-to-super",
            "-",
            "Next Problem=editor/go-to-next-problem",
            "Previous Problem=editor/go-to-previous-problem",
        ],
        s.editor_rows(),
    ));
    rows
}

fn code(s: &MenuState) -> Vec<Row> {
    let ed = s.editor_rows();
    let mut rows = given(&["Quick Fixes...=quick-fixes", "-"], ed);
    let mut refactor = given(&["Rename...=rename"], ed);
    // Not built: refactorings beyond the server's rename.
    refactor.push(Row::Off("Extract Variable"));
    refactor.push(Row::Off("Extract Method"));
    refactor.push(Row::Off("Inline"));
    rows.push(Row::Submenu("Refactor", refactor));
    rows.push(Row::Submenu(
        "Completion",
        given(
            &[
                "Basic=completion",
                "Type-Matching=smart-completion",
                "-",
                "Complete Statement=complete-statement",
            ],
            ed,
        ),
    ));
    rows.extend(given(
        &[
            "-",
            "Reformat Code=reformat-code",
            "Optimize Imports=optimize-imports",
            "-",
            "Documentation=show-documentation",
        ],
        ed,
    ));
    // Not built: the expression's type.
    rows.push(Row::Off("Expression Type"));
    rows.extend(given(&["Parameter Info=show-parameter-info"], ed));
    rows
}

fn run(s: &MenuState) -> Vec<Row> {
    let ed = s.editor_rows();
    let mut rows = vec![
        row("Rerun", "run/rerun", s.ran),
        // Every running configuration, as Fleet's Stop with no tab chosen.
        row("Stop", "stop-run-configurations", s.running),
    ];
    rows.extend(live(&[
        "-",
        "Run & Debug...=run-and-debug",
        "Edit Run Configurations...=run/edit-configurations",
        "Attach to Process...=debugger/attach-to-process",
        "-",
    ]));
    // Not built: Fleet's `run/run-current-file`.
    rows.push(Row::Off("Run Current File"));
    rows.extend(given(
        &[
            "Run in Context=run/run-in-context",
            "Debug in Context=debug/debug-in-context",
        ],
        ed,
    ));
    rows.push(Row::Separator);
    rows.push(Row::Submenu(
        "Debugging Actions",
        given(
            &[
                "Resume=debug/resume",
                "Pause=debug/pause",
                "Stop=debug/stop",
                "-",
                "Step Over=debug/step-over",
                "Step Into=debug/step-into",
                "Step Out=debug/step-out",
            ],
            s.debugging,
        ),
    ));
    rows.push(row("Toggle Breakpoint", "debug/toggle-breakpoint", ed));
    rows.extend(live(&[
        "View Breakpoints...=debug/breakpoints/jump-to-tool",
    ]));
    rows
}

/// Git's rows (the M10 git pass, menu-01 and -02, and the menu lanes'
/// re-check): Sync, Push, Pull and Fetch greyed without a remote, Push
/// also with nothing to push, "Create Git Repository..." inside a
/// repository.
fn git(s: &MenuState) -> Vec<Row> {
    let g = s.git;
    let remote = g.repo && g.remote;
    let compare = g.repo && g.comparable_file && s.editor_rows();
    let current_file = vec![
        row("File History", "git/file-history", g.repo),
        row(
            "Toggle Git Blame",
            "git/toggle-blame",
            g.repo && s.editor_rows(),
        ),
        row("Compare with Branch...", "git/compare-with-branch", compare),
        row("Compare with Commit...", "git/compare-with-commit", compare),
    ];
    vec![
        row("Commit...", "git/commit/jump-to-tool", g.repo),
        row("Sync", "git/pull-and-push", remote),
        row("Push", "git/push", remote && g.can_push),
        row("Pull", "git/pull", remote),
        row("Fetch", "git/fetch", remote),
        Row::Separator,
        row("Show History", "git/history/jump-to-tool", g.repo),
        row("New Branch...", "git/new-branch", g.repo),
        row("Branches...", "git/branches", g.repo),
        Row::Separator,
        Row::Submenu("Current File", current_file),
        Row::Separator,
        row("Create Git Repository...", "git/init", !g.repo),
        // `git/clone` asks for a URL and goes to the network: not built.
        Row::Off("Clone..."),
    ]
}

fn window(s: &MenuState) -> Vec<Row> {
    let mut rows = live(&[
        "New Window=new-workspace",
        "Maximize=maximize-window",
        "Minimize=minimize-window",
    ]);
    if !s.windows.is_empty() {
        rows.push(Row::Separator);
        rows.extend((0..s.windows.len()).map(Row::Window));
    }
    rows
}

fn help() -> Vec<Row> {
    live(&[
        "Search Action...=goto/action",
        "Documentation=help/show-documentation",
        "Report Issue...=help/report-issue",
        "-",
        "About WEEP=show-about-dialog",
    ])
}

/// A Window menu row: the focused tab or tool, then the workspace's name
/// cut in its middle so the row keeps to `WINDOW_ROW_KEEP`; the name alone
/// with neither.
pub fn window_label(focus: Option<&str>, workspace: &str) -> String {
    let prefix = focus.map(|f| format!("{f} — ")).unwrap_or_default();
    let room = WINDOW_ROW_KEEP.saturating_sub(prefix.chars().count());
    let chars: Vec<char> = workspace.chars().collect();
    let name = if chars.len() <= room {
        workspace.to_string()
    } else {
        let tail = WINDOW_NAME_TAIL.min(chars.len());
        let head = room.saturating_sub(tail + 3).max(1);
        let mut out: String = chars[..head].iter().collect();
        out.push_str("...");
        out.extend(&chars[chars.len() - tail..]);
        out
    };
    prefix + &name
}

/// The app's answers to the main menu's ids that need no workspace's view
/// in the focus, or that the workspace does not register itself: they come
/// here when nothing in the focus path answers them.
pub fn init(cx: &mut App) {
    // A window on the startup page (Fleet's "Untitled workspace").
    cx.on_action(|_: &NewWorkspace, cx| crate::start_page::open(None, cx));
    cx.on_action(|_: &MaximizeWindow, cx| in_active_window(cx, |window, _| window.zoom_window()));
    cx.on_action(|_: &ClearRecents, _| Layout::clear_recent_workspaces());
    cx.on_action(|_: &HelpShowDocumentation, cx| cx.open_url(DOCUMENTATION_URL));
    cx.on_action(|_: &HelpReportIssue, cx| cx.open_url(REPORT_ISSUE_URL));
    // Save As... and Unsplit All act on a workspace: `workspace.rs` answers them.
}

/// Runs `f` in the active window once the action's dispatch is over (the
/// window is the dispatch's meanwhile).
fn in_active_window(cx: &mut App, f: impl FnOnce(&mut Window, &mut App) + 'static) {
    if let Some(handle) = cx.active_window() {
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| f(window, cx));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row's label in order, a submenu's after it indented, `-` a
    /// separator, a greyed row in brackets.
    fn outline(rows: &[Row], s: &MenuState, depth: usize, out: &mut Vec<String>) {
        let pad = "  ".repeat(depth);
        for r in rows {
            match r {
                Row::Action { label, live, .. } => out.push(if *live {
                    format!("{pad}{label}")
                } else {
                    format!("{pad}[{label}]")
                }),
                Row::Off(label) => out.push(format!("{pad}[{label}]")),
                Row::Separator => out.push(format!("{pad}-")),
                Row::Submenu(label, rows) => {
                    out.push(format!("{pad}{label} ›"));
                    outline(rows, s, depth + 1, out);
                }
                Row::Recent(i) => out.push(format!("{pad}{}", s.recents[*i].name)),
                Row::Window(i) => out.push(format!("{pad}{}", s.windows[*i])),
            }
        }
    }

    fn submenu(s: &MenuState, name: &str) -> Vec<String> {
        let rows = rows(s);
        let Some(Row::Submenu(_, sub)) = rows
            .iter()
            .find(|r| matches!(r, Row::Submenu(n, _) if *n == name))
        else {
            panic!("{name}");
        };
        let mut out = Vec::new();
        outline(sub, s, 0, &mut out);
        out
    }

    fn ids(rows: &[Row], out: &mut Vec<&'static str>) {
        for r in rows {
            match r {
                Row::Action { id, .. } => out.push(id),
                Row::Submenu(_, rows) => ids(rows, out),
                _ => {}
            }
        }
    }

    /// Fleet's state (a): an editor focused, something in it to undo.
    fn editor_focused() -> MenuState {
        MenuState {
            editor: Some(true),
            can_undo: true,
            soft_wrap: Some(false),
            panel_command: Some(PanelCommand::Maximize),
            git: GitState {
                repo: true,
                comparable_file: true,
                can_push: false,
                remote: false,
            },
            windows: vec!["main.rs — weep".into()],
            ..MenuState::default()
        }
    }

    /// Fleet's state (b): the Files tool focused, no editor.
    fn files_focused() -> MenuState {
        MenuState {
            editor: Some(false),
            ..editor_focused()
        }
    }

    /// The menu names only ids the keymap's table knows, whatever its state
    /// (a row for an unknown id would be dropped).
    #[test]
    fn every_row_is_an_action_the_keymap_knows() {
        let recents = vec![Recent {
            name: "weep".into(),
            path: "~/weep".into(),
            root: "/home/u/weep".into(),
        }];
        for state in [
            MenuState::default(),
            editor_focused(),
            files_focused(),
            MenuState {
                recents,
                split: true,
                splits: true,
                debugging: true,
                ..editor_focused()
            },
        ] {
            let mut all = Vec::new();
            ids(&rows(&state), &mut all);
            assert!(all.len() > 100);
            for id in all {
                assert!(crate::keymap::action_for(id).is_some(), "{id}");
            }
        }
        // Fleet's About id, and WEEP's old one still bound.
        assert!(crate::keymap::action_for("about").is_some());
        assert_eq!(
            crate::keymap::action_title("show-about-dialog"),
            "About WEEP"
        );
    }

    #[test]
    fn file_edit_and_view_are_fleets() {
        let a = editor_focused();
        assert_eq!(
            submenu(&a, "File"),
            [
                "Settings ›",
                "  Settings...",
                "  Select Keymap...",
                "  Edit Keymap...",
                "  Plugins...",
                "-",
                "New File...",
                "[New Folder...]",
                "New Window",
                "-",
                "Open...",
                "Open Recent ›",
                "  [Clear Menu]",
                "[Add Folder to Workspace...]",
                "-",
                "Save File",
                "Save As...",
                "-",
                "Close Tab",
                "Close Window",
            ]
        );
        assert_eq!(
            submenu(&a, "Edit"),
            [
                "Undo",
                "[Redo]",
                "-",
                "Cut",
                "Copy",
                "Paste",
                "[Paste from History...]",
                "-",
                "Find",
                "Replace",
                "-",
                "Find in Files...",
                "Replace in Files...",
                "-",
                "Line ›",
                "  Indent",
                "  Unindent",
                "  -",
                "  Move Line Up",
                "  Move Line Down",
                "  -",
                "  Duplicate Line",
                "  Join Lines",
                "  Delete Line",
                "Comment ›",
                "  Toggle Line Comment",
                "Selection ›",
                "  Expand Selection",
                "  Shrink Selection",
                "  -",
                "  Select All Occurrences",
                "  Add Next Occurrence to Selection",
                "  [Add Previous Occurrence to Selection]",
                "  [Unselect Occurrences]",
                "Multiple Carets ›",
                "  Add Caret Above",
                "  Add Caret Below",
                "  Add Carets to Ends of Selected Lines",
            ]
        );
        assert_eq!(
            submenu(&a, "View"),
            [
                "Tools...",
                "-",
                "Breakpoints",
                "Debug",
                "Debugger Console",
                "Files",
                "Git",
                "History",
                "Search",
                "Symbols",
                "Terminal",
                "-",
                "Side Panels ›",
                "  Left Panel",
                "  Bottom Panel",
                "  Right Panel",
                "  -",
                "  [Hide Active Panel]",
                "  Hide All Panels",
                "  Maximize Editor",
                "-",
                "Layout ›",
                "  [Unsplit]",
                "  [Unsplit All]",
                "  Split Right",
                "  Split Down",
                "-",
                "Color Theme...",
                "[Distraction Free Mode]",
                "Full Screen",
                "Zoom ›",
                "  Reset Zoom",
                "  Zoom In",
                "  Zoom Out",
                "-",
                "Enable Soft Wraps in Current Editor",
            ]
        );
    }

    #[test]
    fn maximize_changes_to_restore_and_is_disabled_without_panels() {
        let mut state = editor_focused();
        state.panel_command = Some(PanelCommand::Restore);
        assert!(submenu(&state, "View").contains(&"  Restore Panels".to_string()));
        state.panel_command = None;
        assert!(submenu(&state, "View").contains(&"  [Maximize Editor]".to_string()));
    }

    #[test]
    fn goto_code_run_window_and_help_are_fleets() {
        let a = editor_focused();
        assert_eq!(
            submenu(&a, "Goto"),
            [
                "Back",
                "Forward",
                "-",
                "Previous Tab",
                "Next Tab",
                "-",
                "Action...",
                "-",
                "All...",
                "File...",
                "Symbol...",
                "Symbol in File...",
                "Line...",
                "-",
                "Usages",
                "Definition",
                "Type Definition",
                "Implementations",
                "Super Symbols",
                "-",
                "Next Problem",
                "Previous Problem",
            ]
        );
        assert_eq!(
            submenu(&a, "Code"),
            [
                "Quick Fixes...",
                "-",
                "Refactor ›",
                "  Rename...",
                "  [Extract Variable]",
                "  [Extract Method]",
                "  [Inline]",
                "Completion ›",
                "  Basic",
                "  Type-Matching",
                "  -",
                "  Complete Statement",
                "-",
                "Reformat Code",
                "Optimize Imports",
                "-",
                "Documentation",
                "[Expression Type]",
                "Parameter Info",
            ]
        );
        assert_eq!(
            submenu(&a, "Run"),
            [
                "[Rerun]",
                "[Stop]",
                "-",
                "Run & Debug...",
                "Edit Run Configurations...",
                "Attach to Process...",
                "-",
                "[Run Current File]",
                "Run in Context",
                "Debug in Context",
                "-",
                "Debugging Actions ›",
                "  [Resume]",
                "  [Pause]",
                "  [Stop]",
                "  -",
                "  [Step Over]",
                "  [Step Into]",
                "  [Step Out]",
                "Toggle Breakpoint",
                "View Breakpoints...",
            ]
        );
        assert_eq!(
            submenu(&a, "Window"),
            ["New Window", "Maximize", "Minimize", "-", "main.rs — weep"]
        );
        assert_eq!(
            submenu(&a, "Help"),
            [
                "Search Action...",
                "Documentation",
                "Report Issue...",
                "-",
                "About WEEP",
            ]
        );
    }

    #[test]
    fn git_rows_grey_without_a_remote_or_an_editor() {
        assert_eq!(
            submenu(&files_focused(), "Git"),
            [
                "Commit...",
                "[Sync]",
                "[Push]",
                "[Pull]",
                "[Fetch]",
                "-",
                "Show History",
                "New Branch...",
                "Branches...",
                "-",
                "Current File ›",
                "  File History",
                "  [Toggle Git Blame]",
                "  [Compare with Branch...]",
                "  [Compare with Commit...]",
                "-",
                "[Create Git Repository...]",
                "[Clone...]",
            ]
        );
        let pushed = MenuState {
            git: GitState {
                repo: true,
                comparable_file: true,
                can_push: true,
                remote: true,
            },
            ..editor_focused()
        };
        let git = submenu(&pushed, "Git");
        assert_eq!(git[1..5], ["Sync", "Push", "Pull", "Fetch"]);
        assert_eq!(git[12], "  Toggle Git Blame");
    }

    #[test]
    fn compare_current_file_needs_an_editor_file_but_no_remote() {
        let mut state = editor_focused();
        let items = |state: &MenuState| submenu(state, "Git")[13..15].to_vec();
        assert_eq!(
            items(&state),
            ["  Compare with Branch...", "  Compare with Commit..."]
        );
        state.git.comparable_file = false;
        assert_eq!(items(&state), items(&files_focused()));
        state.git.comparable_file = true;
        state.git.repo = false;
        assert_eq!(items(&state), items(&files_focused()));
    }

    /// Fleet's state (b): the rows that act in an editor grey, New Folder...
    /// and Hide Active Panel come alive.
    #[test]
    fn without_an_editor_its_rows_grey() {
        let b = MenuState {
            can_undo: false,
            soft_wrap: None,
            ..files_focused()
        };
        let file = submenu(&b, "File");
        assert!(file.contains(&"New Folder...".to_string()));
        assert!(file.contains(&"[Save File]".to_string()));
        assert!(file.contains(&"[Save As...]".to_string()));
        let edit = submenu(&b, "Edit");
        assert_eq!(edit[..2], ["[Undo]", "[Redo]"]);
        assert_eq!(edit[3..6], ["Cut", "Copy", "Paste"]);
        assert_eq!(edit[8..10], ["[Find]", "[Replace]"]);
        assert!(edit
            .iter()
            .filter(|r| r.starts_with("  ") && r.trim() != "-")
            .all(|r| r.starts_with("  [")));
        let view = submenu(&b, "View");
        assert!(view.contains(&"  Hide Active Panel".to_string()));
        assert!(view.contains(&"  [Split Right]".to_string()));
        assert!(view.contains(&"  Split Down".to_string()));
        assert_eq!(
            view.last().unwrap(),
            "[Toggle Soft Wraps in Current Editor]"
        );
        let goto = submenu(&b, "Goto");
        assert!(goto[..13].iter().all(|r| !r.starts_with('[')));
        assert!(goto[14..].iter().all(|r| r == "-" || r.starts_with('[')));
        assert!(submenu(&b, "Code")
            .iter()
            .filter(|r| r.trim() != "-" && !r.ends_with('›'))
            .all(|r| r.trim_start().starts_with('[')));
        let run = submenu(&b, "Run");
        assert_eq!(run[8..10], ["[Run in Context]", "[Debug in Context]"]);
        assert_eq!(run[19], "[Toggle Breakpoint]");
        assert_eq!(run[20], "View Breakpoints...");
    }

    /// The rows greyed by what there is come alive with it.
    #[test]
    fn content_rows_follow_what_there_is() {
        let s = MenuState {
            can_redo: true,
            paste_history: true,
            split: true,
            splits: true,
            ran: true,
            running: true,
            debugging: true,
            soft_wrap: Some(true),
            recents: vec![Recent {
                name: "weep".into(),
                path: "~/weep".into(),
                root: "/home/u/weep".into(),
            }],
            ..editor_focused()
        };
        let file = submenu(&s, "File");
        let at = file.iter().position(|r| r == "Open Recent ›").unwrap();
        assert_eq!(file[at + 1..at + 4], ["  weep", "  -", "  Clear Menu"]);
        let edit = submenu(&s, "Edit");
        assert_eq!(edit[1], "Redo");
        assert_eq!(edit[6], "Paste from History...");
        let view = submenu(&s, "View");
        assert!(view.contains(&"  Unsplit All".to_string()));
        assert_eq!(view.last().unwrap(), "Disable Soft Wraps in Current Editor");
        let run = submenu(&s, "Run");
        assert_eq!(run[..2], ["Rerun", "Stop"]);
        assert_eq!(run[12], "  Resume");
    }

    /// macOS's bar does not know the focus: no row greys by it.
    #[test]
    fn an_unknown_focus_greys_nothing_by_it() {
        let s = MenuState::default();
        let view = submenu(&s, "View");
        assert!(view.contains(&"  Hide Active Panel".to_string()));
        assert_eq!(view.last().unwrap(), "Toggle Soft Wraps in Current Editor");
        assert!(submenu(&s, "File").contains(&"New Folder...".to_string()));
        assert!(submenu(&s, "Edit").contains(&"Find".to_string()));
    }

    #[test]
    fn a_long_workspace_name_is_cut_in_its_middle() {
        // Fleet's row for the probe's fixture (the menu lanes' probe).
        assert_eq!(
            window_label(
                Some("main.rs"),
                "probe-fixture-with-a-deliberately-long-workspace-name"
            ),
            "main.rs — probe-fixture-...ly-long-workspace-name"
        );
        // Fleet's "Files — probe-fixture-wit...": one character more there.
        assert_eq!(
            window_label(
                Some("Files"),
                "probe-fixture-with-a-deliberately-long-workspace-name"
            ),
            "Files — probe-fixture-wi...ly-long-workspace-name"
        );
        assert_eq!(window_label(None, "weep"), "weep");
        assert_eq!(window_label(Some("a.rs"), "äbcdé"), "a.rs — äbcdé");
    }
}
