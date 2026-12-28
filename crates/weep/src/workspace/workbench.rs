//! The M3 workbench on the workspace: the Goto panel (with Fleet's Text
//! Search tab), the Search tool, the Files tool's menu and multi-select
//! actions, context menus and the main menu, confirm dialogs, notifications,
//! local-history snapshots, recent workspaces and the quit confirmation. A
//! child module so it reaches the workspace's private state; `workspace.rs`
//! keeps the shell (panels, splits, tabs, the status bar) and M2's editor
//! actions.

use super::closing::Asking;
use super::*;
use crate::actions::{CopyTabIntoNewWindow, MoveTabIntoNewWindow};
use crate::actions::{
    DiffTwoFiles, DiffWithClipboard, GitBranches, GitCommitJumpToTool, GitFileHistory,
    GitHistoryJumpToTool, GitNewBranch, GitPull, GitPush, GitRevert, GitShowDiff, GitToggleBlame,
    NewDiffTab, OpenInSplit, SplitRight,
};
use crate::dialog::{ConfirmDialog, DialogButton, DialogEvent};
use crate::diff_view::{DiffSource, DiffView, DiffViewEvent};
use crate::document::DocumentEvent;
use crate::editor::EditorView;
use crate::file_tree::FileTarget;
use crate::git_tool::{CommitAction, GitToolEvent, HistoryToolEvent, IndexEdit};
use crate::goto::{GotoEvent, GotoMode, GotoPanel, GotoSources, GotoTarget};
use crate::keymap::{action_for, hint_for, is_editor_action};
use crate::main_menu::{MenuState as MainMenuState, Row as MainMenuRow};
use crate::menu::{ContextMenu, MenuEntry, MenuEvent, MenuItem};
use crate::notifications::{Level, Notifications};
use crate::search_tool::{SearchTool, SearchToolEvent};
use crate::settings_view::SettingsView;
use gpui::{deferred, Action, BoxShadow};
use gpui::{AnyElement, ClipboardItem, FocusHandle};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use weep_git::StatusEntry;
use weep_search::watch::{renamed, FileId};
use weep_search::{FileIndex, FileMatches, GrepQuery, Replacement};

/// What runs when a confirm dialog's button is pressed: the button's index.
pub(super) type DialogCallback = Box<dyn FnOnce(&mut Workspace, usize, &mut Context<Workspace>)>;

/// The chords for the three panel toggles' tooltips.
pub(super) fn toggle_hints(cx: &App) -> [Option<SharedString>; 3] {
    [
        hint_for(cx, "toggle-left-panel").map(Into::into),
        hint_for(cx, "toggle-bottom-panel").map(Into::into),
        hint_for(cx, "toggle-right-panel").map(Into::into),
    ]
}

/// Which panel a tool opens in when Goto or the toolbar asks for it:
/// Fleet's fresh window puts Files, Search, Git and History on the left;
/// the run-time tools below; the rest on the right (estimate). M8 (batch
/// 13): the Debug tool opens in the right panel, Breakpoints beside it; the
/// Debugger Console below, by the session's run tab. M9's tools: see the arm.
pub(super) fn tool_side(tool: Tool) -> Side {
    match tool {
        Tool::Files | Tool::Search | Tool::Git | Tool::History | Tool::Snapshots => Side::Left,
        // M12: with the Files, as the IDEs keep it (estimate).
        Tool::Bookmarks => Side::Left,
        Tool::Terminal | Tool::Run | Tool::DebuggerConsole | Tool::BuildOutput | Tool::Problems => {
            Side::Bottom
        }
        Tool::Debug | Tool::Breakpoints => Side::Right,
        Tool::Notifications | Tool::Preview => Side::Right,
        // M10: the devkit's Gallery tool, below where its banners have the
        // window's width (estimate: Fleet's place unseen).
        Tool::Gallery => Side::Bottom,
        // M9 (estimates, Fleet has none of these): what a run fills below,
        // by the run tools; what describes the code or the stopped program
        // on the right, by the Debug tool.
        Tool::Tests | Tool::Memory | Tool::Disassembly => Side::Bottom,
        Tool::CallHierarchy | Tool::Cargo | Tool::Coverage | Tool::ParallelStacks => Side::Right,
        // The databases pack (estimate, Fleet has no such tool): what
        // describes a database on the right, the file tree staying in view.
        Tool::Database => Side::Right,
        // Beside it, for the same reason (estimate: Fleet's place unseen).
        Tool::Docker => Side::Right,
        // What a run gave, below with the run-time tools (estimate).
        Tool::QueryOutput => Side::Bottom,
        Tool::PythonConsole | Tool::FsharpConsole | Tool::DotnetPackages => Side::Bottom,
        // M12: on the left, by Files, as RustRover's Structure opens
        // (estimate: Fleet's place unseen).
        Tool::Structure => Side::Left,
        // M12: below, as the IDEs keep their TODO tool (`../jetbrains-probe`,
        // RustRover's tool windows).
        Tool::Todo => Side::Bottom,
        // Not a tool (an editor tab dropped on a panel); never asked for.
        Tool::Docked => Side::Bottom,
        // A pack's tool: below, with the lists the run-time tools fill, as
        // the TODO and Problems tools (estimate).
        Tool::Pack(_) => Side::Bottom,
    }
}

/// What the tools take from a new file index, read with the walk off the
/// main thread: each is a pass over every file of the workspace.
struct Indexed {
    present: crate::pack::Present,
    manifests: Vec<crate::pack::Manifests<std::sync::Arc<weep_cargo::BuildTool>>>,
    databases: super::databases::DatabaseFiles,
    languages: Vec<&'static weep_lang::Language>,
}

impl Indexed {
    fn of(root: &Path, entries: &[String]) -> Indexed {
        Indexed {
            present: crate::pack::Present::at(root, entries),
            manifests: super::cargo::build_manifests_at(root, entries),
            databases: super::databases::DatabaseFiles::among(root, entries),
            languages: super::smart::index_languages(entries),
        }
    }
}

impl Workspace {
    // ---- setup ----------------------------------------------------------------------

    /// The open documents' unsaved text, read through the workspace when a
    /// search runs (the Search tool's and the Goto panel's Text Search tab).
    /// Weak: the workspace holds the Search tool, which holds this, and a
    /// closed window is let go of.
    pub(super) fn overrides(cx: &mut Context<Self>) -> crate::search_tool::Overrides {
        let ws = cx.weak_entity();
        Rc::new(move |cx| {
            let Some(ws) = ws.upgrade() else {
                return HashMap::new();
            };
            ws.read(cx)
                .documents
                .iter()
                .filter_map(|d| {
                    let d = d.read(cx);
                    Some((d.path.clone()?, d.buffer.rope().clone()))
                })
                .collect()
        })
    }

    /// The Search tool in the panel (`search/jump-to-tool`).
    pub(super) fn make_search_tool(
        root: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SearchTool> {
        let overrides = Self::overrides(cx);
        cx.new(|cx| SearchTool::new(root, overrides, window, cx))
    }

    fn wire_search(&self, instance: usize, window: &mut Window, cx: &mut Context<Self>) {
        let view = &self.searches[&instance];
        let tab = ToolTab {
            tool: Tool::Search,
            instance,
        };
        cx.subscribe_in(view, window, move |this, _, event, window, cx| {
            this.on_search_tool_event(tab, event, window, cx)
        })
        .detach();
        cx.observe(view, |_, _, cx| cx.notify()).detach();
    }

    /// Wires the M3 entities once the workspace exists.
    pub(super) fn init_workbench(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // M10: the Notifications popup closes when the focus leaves it.
        cx.on_focus_out(&self.notifications_focus, window, |this, _, window, cx| {
            this.notifications_blurred(window, cx)
        })
        .detach();
        self.wire_search(0, window, cx);
        let git_tool = self.git_tool.clone();
        cx.subscribe_in(
            &git_tool,
            window,
            |this, _, event: &GitToolEvent, window, cx| match event {
                GitToolEvent::Stage(edit) => this.stage_git_edit(edit, cx),
                GitToolEvent::IndexChanged => this.refresh_git(cx),
                GitToolEvent::Changed => this.files_changed(cx),
                GitToolEvent::Diff { path, preview } => {
                    this.show_changed_files(Some(path.clone()), *preview, cx)
                }
                GitToolEvent::CheckHead { path, preview } => {
                    this.begin_revision(cx);
                    this.git_tool.update(cx, |tool, cx| {
                        tool.check_head_file(path.clone(), *preview, window, cx);
                    });
                }
                GitToolEvent::Revert(entry) => this.revert_entries(vec![entry.clone()], cx),
                GitToolEvent::FileMenu { path, at } => {
                    let rows = this
                        .git_tool
                        .update(cx, |tool, cx| tool.file_menu(path, cx));
                    if !rows.is_empty() {
                        this.begin_revision(cx);
                        this.open_menu(rows, *at, None, cx);
                    }
                }
                GitToolEvent::Push => this.git_push(&GitPush, window, cx),
                GitToolEvent::Publish(row) => this.push_branch_row(row.clone(), cx),
                GitToolEvent::SelectUpstream(name) => this.select_upstream(name.clone(), cx),
                GitToolEvent::Options(at) => this.show_git_options(*at, cx),
                GitToolEvent::Pull { target, then_push } => {
                    this.fetch_then_apply(target.clone(), *then_push, cx)
                }
                GitToolEvent::Branches(at) => this.branches_menu(*at, cx),
                GitToolEvent::OpenFile(path) => {
                    this.edit_git_file(crate::git_tool::GitEdit::Working(path.clone()), cx)
                }
            },
        )
        .detach();
        let history_tool = self.history_tool.clone();
        cx.subscribe_in(
            &history_tool,
            window,
            |this, _, event: &HistoryToolEvent, window, cx| match event {
                HistoryToolEvent::Chip(which, at) => {
                    this.show_history_chip(*which, *at, window, cx)
                }
            },
        )
        .detach();
        cx.subscribe(&git_tool, |this, _, event: &CommitAction, cx| {
            this.commit_action(event, false, cx)
        })
        .detach();
        cx.subscribe(&history_tool, |this, _, event: &CommitAction, cx| {
            this.commit_action(event, true, cx)
        })
        .detach();
        let notifications = self.notifications.clone();
        cx.observe(&notifications, |_, _, cx| cx.notify()).detach();
        self.reindex(cx);
    }

    /// Rebuilds the file list for `goto/file` on the background executor;
    /// one walk at a time, one asked for meanwhile running after it
    /// (`folders.rs`, `Walks`).
    pub(super) fn reindex(&mut self, cx: &mut Context<Self>) {
        let Some(generation) = self.folders.walks.start() else {
            return;
        };
        let root = self.root.clone();
        let exclude = crate::settings::for_root(cx, &root).files_exclude(); // M10
        let before = self.file_index.clone();
        let recent = self.recent.clone();
        let ids = self.recent_ids.clone();
        cx.spawn(async move |this, cx| {
            let (index, stamps, took, found, recent) = cx
                .background_spawn(async move {
                    let start = std::time::Instant::now();
                    let (index, stamps) = FileIndex::build_stamped(&root, &exclude);
                    let took = start.elapsed();
                    // What the tools read from every file, read here too:
                    // over a tree of 277,000 files it took 770 ms, which on
                    // the main thread held the window (`docs/fleet-probe.md`).
                    let found = Indexed::of(&root, index.entries());
                    // The recent files another program renamed since the
                    // last walk, and which files the others are now.
                    let renames = renamed(&before, &index, &recent, &ids);
                    let ids: HashMap<PathBuf, FileId> = recent
                        .into_iter()
                        .filter_map(|p| FileId::read(&p).map(|id| (p, id)))
                        .collect();
                    (index, stamps, took, found, (renames, ids))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (take, again) = this.folders.walks.end(generation);
                if again {
                    this.reindex(cx);
                }
                if !take {
                    return;
                }
                let before = std::mem::replace(&mut this.file_index, Arc::new(index));
                this.recent_renamed(recent.0, recent.1);
                // Its folders are looked at for files other programs make,
                // the next look waiting by the walk's time too.
                this.folders_walked(stamps, took);
                // M11: the languages present, for the tools that wait for one.
                this.present = found.present;
                // A pack's runners and build tool, once its language is here.
                this.pack_seams_present(cx);
                // The C# and F# pack's rung 6: the output's links by the
                // languages present.
                this.link_forms_present(cx);
                // Web pack: what only a native debugger has is not listed
                // where the languages present are debugged by another.
                let native = this.present.has(crate::pack::Rung::NativeDebug);
                this.debug_views.breakpoints.update(cx, |b, cx| {
                    if b.native != native {
                        b.native = native;
                        cx.notify();
                    }
                });
                // M10: a language's toolchain shows once a file of it is here.
                this.toolchains_indexed(cx);
                // M12: the build tools' manifests below the root are known now.
                this.build_tools_indexed(found.manifests, cx);
                // A file whose own text names what it starts (a request
                // file), opened before the index knew its language here.
                this.places_indexed(cx);
                // The databases pack: its tool shows once a file of it is here.
                this.databases.files = found.databases;
                this.databases_indexed(cx);
                // The web pack's step 2: the "On reformat" settings rows.
                this.formatting_indexed();
                // The web pack's step 7: the markers, the plugins, the
                // watched files (`smart/frameworks.rs`).
                this.frameworks_indexed(&before, found.languages, cx);
                // The C# and F# pack's rung 1: a server told its projects
                // hears of new ones (`smart/projects.rs`).
                this.projects_indexed();
                // The index replaced is freed off the main thread too.
                cx.background_spawn(async move { drop(before) }).detach();
                cx.notify();
            });
        })
        .detach();
    }

    /// After a file was created, renamed, moved or deleted: the tree, the
    /// file index, the Search tool and an open Text Search follow.
    pub(super) fn files_changed(&mut self, cx: &mut Context<Self>) {
        // M12: the Problems tool forgets the files that are gone.
        self.problems_files_changed(cx);
        self.file_tree.update(cx, |tree, cx| tree.reload(cx));
        self.refresh_git(cx);
        self.reindex(cx);
        self.refresh_searches(cx);
        self.todo_files_changed(cx); // M12
    }

    fn refresh_searches(&mut self, cx: &mut Context<Self>) {
        for view in self.searches.values() {
            view.update(cx, |tool, cx| tool.invalidate(cx));
        }
        if let Some(goto) = &self.goto {
            let open = self.open_document_fn(cx);
            goto.update(cx, |g, cx| g.refresh(open, cx));
        }
    }

    pub(super) fn notify(
        &mut self,
        level: Level,
        title: impl Into<SharedString>,
        message: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.notifications
            .update(cx, |n, cx| n.push(level, title, message, cx));
    }

    pub(super) fn notify_error(&mut self, title: &str, message: String, cx: &mut Context<Self>) {
        eprintln!("weep: {title}: {message}");
        self.notify(Level::Error, title.to_string(), Some(message), cx);
    }

    /// Remembers `path` as the most recently shown file.
    pub(super) fn touch_recent(&mut self, path: &Path) {
        // A response document's file goes with its tab: nothing to reopen.
        if super::http::is_response(path) {
            return;
        }
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(50);
        if let Some(id) = FileId::read(path) {
            self.recent_ids.insert(path.to_path_buf(), id);
        }
    }

    /// After a walk: the recent files another program renamed take their
    /// new names, in their places in the list. Their tabs, and all else
    /// kept under the old path, stay as they are: the open document is
    /// shown as deleted, as when the walk could not tell.
    fn recent_renamed(&mut self, renames: Vec<(PathBuf, PathBuf)>, ids: HashMap<PathBuf, FileId>) {
        for (path, id) in ids {
            self.recent_ids.insert(path, id);
        }
        for (from, to) in &renames {
            for path in self.recent.iter_mut().filter(|p| *p == from) {
                *path = to.clone();
            }
            if let Some(id) = self.recent_ids.remove(from) {
                self.recent_ids.insert(to.clone(), id);
            }
        }
        let mut seen = std::collections::HashSet::new();
        self.recent.retain(|path| seen.insert(path.clone()));
        self.recent_ids.retain(|path, _| seen.contains(path));
        if !renames.is_empty() {
            self.save_layout();
        }
    }

    /// Focus moves after the current update, through this workspace's window.
    pub(super) fn focus_later(&self, handle: FocusHandle, cx: &mut Context<Self>) {
        let window = self.window;
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| handle.focus(window, cx));
        });
    }

    /// The files an action on "the current file" means: every selected row
    /// when the tree has the focus (the root row excepted), else the active tab's file.
    pub(super) fn target_files(&self, window: &Window, cx: &App) -> Vec<PathBuf> {
        let tree = self.file_tree.read(cx);
        if tree.focus_handle(cx).contains_focused(window, cx) {
            let root = tree.root_path().to_path_buf();
            return tree
                .selected_paths()
                .into_iter()
                .filter(|p| *p != root)
                .collect();
        }
        self.active_editor()
            .and_then(|e| e.read(cx).path(cx))
            .into_iter()
            .collect()
    }

    // ---- dialogs ----------------------------------------------------------------------

    /// Fleet's confirm dialog; `on` runs with the index of the button pressed.
    pub(super) fn confirm(
        &mut self,
        title: String,
        message: Option<SharedString>,
        buttons: Vec<DialogButton>,
        cx: &mut Context<Self>,
        on: impl FnOnce(&mut Workspace, usize, &mut Context<Workspace>) + 'static,
    ) {
        let asking = Asking::Other;
        self.confirm_holding(asking, Vec::new(), title, message, buttons, cx, on);
    }

    /// `confirm` with Fleet's "Do not ask again" check box: `on` also gets
    /// whether it was ticked.
    pub(super) fn confirm_checked(
        &mut self,
        title: String,
        message: Option<SharedString>,
        buttons: Vec<DialogButton>,
        cx: &mut Context<Self>,
        on: impl FnOnce(&mut Workspace, usize, bool, &mut Context<Workspace>) + 'static,
    ) {
        self.confirm(title, message, buttons, cx, |_, _, _| {});
        let Some(dialog) = self.dialog.clone() else {
            return;
        };
        dialog.update(cx, |d, cx| d.set_check("Do not ask again", cx));
        self.dialog_callback = Some(Box::new(move |this, ix, cx| {
            let checked = dialog.read(cx).checked();
            on(this, ix, checked, cx)
        }));
    }

    /// `confirm`, with nothing but the answer writing `documents` while the
    /// dialog is open (`workspace/closing.rs`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn confirm_holding(
        &mut self,
        asking: Asking,
        documents: Vec<EntityId>,
        title: String,
        message: Option<SharedString>,
        buttons: Vec<DialogButton>,
        cx: &mut Context<Self>,
        on: impl FnOnce(&mut Workspace, usize, &mut Context<Workspace>) + 'static,
    ) {
        // A dialog it replaces counts as cancelled.
        let released = self.unwritten.dialog_opens(documents);
        self.let_go(released, cx);
        if self.asking.replace(asking) == Some(Asking::Quit) {
            closing::quit_cancelled(cx);
        }
        let dialog = cx.new(|cx| ConfirmDialog::new(title, message, buttons, cx));
        cx.subscribe(&dialog, |this, dialog, event: &DialogEvent, cx| {
            if this.dialog.as_ref() != Some(&dialog) {
                return;
            }
            this.dialog = None;
            let callback = this.dialog_callback.take();
            // Off before the answer is carried out, which may put up
            // another dialog with its own.
            let documents = this.unwritten.dialog_closes();
            let cancel = dialog.read(cx).cancels(event);
            let asking = this.asking.take();
            if cancel && asking == Some(Asking::Quit) {
                closing::quit_cancelled(cx);
            }
            if let (DialogEvent::Chosen(ix), Some(callback)) = (event, callback) {
                callback(this, *ix, cx);
            }
            let released = this.unwritten.release(documents, cancel);
            this.let_go(released, cx);
            // M13: a question cancelled from a terminal leaves the user
            // typing there.
            match this.dialog_terminal.take().filter(|_| cancel) {
                Some(terminal) => this.focus_later(terminal, cx),
                None => {
                    let closed = dialog.read(cx).focus_handle(cx);
                    this.focus_after(closed, cx);
                }
            }
            cx.notify();
        })
        .detach();
        let handle = dialog.read(cx).focus_handle(cx);
        self.dialog = Some(dialog);
        self.dialog_callback = Some(Box::new(on));
        self.remember_terminal(cx);
        self.focus_later(handle, cx);
        cx.notify();
    }

    // ---- menus -------------------------------------------------------------------------

    pub(super) fn open_menu(
        &mut self,
        entries: Vec<MenuEntry>,
        position: Point<Pixels>,
        return_focus: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) {
        if entries.is_empty() {
            return;
        }
        let menu = cx.new(|cx| ContextMenu::new(entries, position, return_focus, cx));
        self.show_menu(menu, cx);
    }

    /// The toolbar button whose popup is open: what a press on that button
    /// closes, so that its click does not open it again (`toolbar::PressedOver`).
    pub(super) fn toolbar_popup(&self, cx: &App) -> Option<crate::toolbar::Button> {
        use crate::toolbar::Button;
        if let Some(button) = self.menu_button.filter(|_| self.menu.is_some()) {
            return Some(button);
        }
        if let Some(goto) = &self.goto {
            return match goto.read(cx).mode() {
                GotoMode::Tools => Some(Button::Tools),
                GotoMode::Everything => Some(Button::Search),
                _ => None,
            };
        }
        if self.run_popup.is_some() {
            return Some(Button::Run);
        }
        self.smart.card_open.then_some(Button::SmartMode)
    }

    /// Shows a menu made elsewhere (a filter menu, `git_forms.rs`).
    pub(super) fn show_menu(&mut self, menu: Entity<ContextMenu>, cx: &mut Context<Self>) {
        cx.set_global(crate::tooltip::MenuShown(true));
        self.menu_button = None;
        cx.subscribe(&menu, |this, menu, _: &MenuEvent, cx| {
            // Activated or dismissed: the menu goes either way.
            if this.menu.as_ref() == Some(&menu) {
                this.menu = None;
                cx.set_global(crate::tooltip::MenuShown(false));
                cx.notify();
            }
        })
        .detach();
        let handle = menu.read(cx).focus_handle(cx);
        // A menu this one replaces is no view to go back to.
        let replaced = self.menu.as_ref().map(|m| m.read(cx).focus_handle(cx));
        self.menu = Some(menu.clone());
        let window = self.window;
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                let before = window.focused(cx).filter(|f| Some(f) != replaced.as_ref());
                menu.update(cx, |menu, _| menu.return_focus_or(before));
                handle.focus(window, cx);
            });
        });
        cx.notify();
    }

    /// Rows from Fleet action ids; `"-"` is a separator, `"label...=id"`
    /// a row with its own label (Fleet writes an ellipsis on rows that ask).
    fn entries(specs: &[&str], cx: &App) -> Vec<MenuEntry> {
        specs
            .iter()
            .filter_map(|spec| {
                if *spec == "-" {
                    Some(MenuEntry::Separator)
                } else if let Some((label, id)) = spec.split_once('=') {
                    MenuEntry::labelled(label.to_string(), id, cx)
                } else {
                    MenuEntry::action(spec, cx)
                }
            })
            .collect()
    }

    /// `Open In ›`, as Fleet's tree and tab menus carry it.
    fn open_in_submenu(cx: &App) -> MenuEntry {
        MenuEntry::submenu(
            "Open In",
            Self::entries(
                &[
                    "Associated Application=open-in-associated-application",
                    "File Manager=files/show-in-file-manager",
                ],
                cx,
            ),
        )
    }

    fn file_menu(
        &self,
        clicked: &FileTarget,
        selected: &[FileTarget],
        cx: &mut Context<Self>,
    ) -> Vec<MenuEntry> {
        let mut entries = Self::entries(
            &[
                "New File...=new-file",
                "New Folder...=files/new-folder",
                "-",
            ],
            cx,
        );
        // A folder's menu has Find in Files and no Open in Split (ninth pass,
        // seen again on Linux in the M10 pass).
        if clicked.is_dir {
            entries.extend(Self::entries(&["Find in Files...=find-in-path"], cx));
        } else {
            entries.extend(MenuEntry::labelled("Open in Split", "open-in-split", cx));
        }
        entries.push(Self::open_in_submenu(cx));
        entries.extend(Self::entries(
            &["-", "Rename...=files/rename", "Delete...=files/delete", "-"],
            cx,
        ));
        entries.push(MenuEntry::disabled("Cut"));
        entries.push(MenuEntry::disabled("Copy"));
        entries.extend(Self::entries(&["copy-path", "copy-relative-path"], cx));
        entries.push(MenuEntry::disabled("Paste"));
        entries.push(MenuEntry::Separator);
        let mut git = Self::git_menu(cx);
        for entry in &mut git {
            let MenuEntry::Item(item) = entry else {
                continue;
            };
            let workspace = cx.weak_entity();
            let path = clicked.path.clone();
            if item.action.partial_eq(&GitToggleBlame) {
                item.enabled &= self.repo.is_some() && !clicked.is_dir && selected.len() == 1;
                item.on_select = Some(Rc::new(move |_, cx| {
                    let _ = workspace.update(cx, |ws, cx| ws.toggle_file_blame(&path, cx));
                }));
            } else if item.action.partial_eq(&GitShowDiff) {
                item.enabled &= self.repo.is_some();
                item.on_select = Some(Rc::new(move |_, cx| {
                    let _ = workspace
                        .update(cx, |ws, cx| ws.open_changed_files(Some(path.clone()), cx));
                }));
            } else if item.action.partial_eq(&GitFileHistory) {
                item.enabled &= self.repo.is_some();
                item.on_select = Some(Rc::new(move |window, cx| {
                    let _ = workspace.update(cx, |ws, cx| {
                        ws.show_file_history(Some(path.clone()), window, cx)
                    });
                }));
            } else if item.action.partial_eq(&GitRevert) {
                let targets = self.without_root(selected.to_vec(), cx);
                item.enabled &= self.repo.is_some() && !targets.is_empty();
                item.on_select = Some(Rc::new(move |_, cx| {
                    let _ = workspace.update(cx, |ws, cx| ws.revert_targets(targets.clone(), cx));
                }));
            }
        }
        entries.push(MenuEntry::submenu("Git", git));
        entries
    }

    fn git_menu(cx: &App) -> Vec<MenuEntry> {
        Self::entries(
            &[
                "Commit...=git/commit/jump-to-tool",
                "git/push",
                "git/pull",
                "-",
                "Show Diff=git/interline-toolbar/show-diff",
                "Revert...=git/revert",
                "-",
                "git/toggle-blame",
                "Show History=git/file-history",
                "new-diff-tab-tool",
            ],
            cx,
        )
    }

    /// The tree menu's "Open in Split" (a row without an action id of its
    /// own in Fleet): a split to the right showing the file.
    pub(super) fn open_in_split(
        &mut self,
        _: &OpenInSplit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.target_file(window, cx) else {
            return;
        };
        if path.is_dir() {
            return;
        }
        self.goto_editor(&path, true, window, cx, |_, _| {});
    }

    /// `showShortcuts` (Fleet: "Make the shortcuts that you are using at the
    /// moment appear on the screen"): every chord with a modifier or a
    /// function key shows in the pill at the window's bottom for a moment.
    /// gpui runs the key bindings before any element listener and a bound
    /// keystroke never reaches them, so the interceptor that runs before the
    /// bindings is the hook (estimate: Fleet shows the chords that ran an
    /// action).
    pub(super) fn watch_shortcuts(&mut self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        cx.intercept_keystrokes(move |event, _, cx| {
            let k = &event.keystroke;
            let chord = k.modifiers.control || k.modifiers.alt || k.modifiers.platform;
            let function =
                k.key.len() > 1 && k.key.starts_with('f') && k.key[1..].parse::<u8>().is_ok();
            if !(chord || function) || !Self::settings(cx).show_shortcuts() {
                return;
            }
            let text = crate::keymap::presentable(&k.display(cx.platform_info().os).to_string());
            let _ = weak.update(cx, |this, cx| this.show_shortcut(text.into(), cx));
        })
        .detach();
    }

    fn show_shortcut(&mut self, text: SharedString, cx: &mut Context<Self>) {
        self.shortcut_hint = Some(text);
        self.shortcut_generation = self.shortcut_generation.wrapping_add(1);
        let generation = self.shortcut_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.shortcut_generation == generation {
                    this.shortcut_hint = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn render_shortcut_overlay(&self, theme: &Theme, m: &Metrics) -> Option<AnyElement> {
        let text = self.shortcut_hint.clone()?;
        let tui_theme = theme.clone();
        let tui_text = text.clone();
        let fleet = Self::shortcut_overlay_fleet(text, theme, m);
        Some(
            crate::skin::with_window(move |window, cx| {
                if crate::skin::Skin::current(cx) != crate::skin::Skin::Tui {
                    return fleet;
                }
                // A row of cells on the overlay's colour, a cell of margin each
                // side, centred on the grid a few rows above the status bar.
                let theme = tui_theme;
                let cell = crate::skin::Cell::current(cx);
                let viewport = window.viewport_size();
                let win_cols = crate::skin::Cell::fit(viewport.width, cell.w);
                let win_rows = crate::skin::Cell::fit(viewport.height, cell.h);
                let cols = crate::skin::Cell::text_cols(&tui_text) + 2;
                deferred(
                    div()
                        .absolute()
                        .left(cell.cols(win_cols.saturating_sub(cols) / 2))
                        .top(cell.rows(win_rows.saturating_sub(5)))
                        .w(cell.cols(cols))
                        .h(px(cell.h))
                        .px(px(cell.w))
                        .whitespace_nowrap()
                        .bg(theme.shortcut_overlay_bg)
                        .font_family(theme.mono_font.clone())
                        .text_size(px(cell.font_size))
                        .line_height(px(cell.h))
                        .text_color(theme.shortcut_overlay_text)
                        .child(tui_text),
                )
                .with_priority(100)
                .into_any_element()
            })
            .into_any_element(),
        )
    }

    fn shortcut_overlay_fleet(text: SharedString, theme: &Theme, m: &Metrics) -> AnyElement {
        deferred(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(m.shortcut_overlay_bottom))
                .flex()
                .justify_center()
                .child(
                    div()
                        .h(px(m.shortcut_overlay_height))
                        .px(px(m.shortcut_overlay_pad_x))
                        .flex()
                        .items_center()
                        .rounded(px(m.shortcut_overlay_radius))
                        .bg(theme.shortcut_overlay_bg)
                        .font(theme.ui_font.clone())
                        .text_size(px(m.shortcut_overlay_font))
                        .text_color(theme.shortcut_overlay_text)
                        .child(text),
                ),
        )
        .with_priority(100)
        .into_any_element()
    }

    /// Reads the branch and every file's git status again: on open, after
    /// a save or a file operation, and every fifth disk poll. Every `git`
    /// call runs on the background executor: one takes seconds on a network
    /// share, and on the UI thread that froze the window until Windows
    /// offered to close it. A refresh asked for while one is reading runs
    /// after it, so the calls never pile up.
    pub(super) fn refresh_git(&mut self, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        if self.git_refreshing {
            self.git_refresh_again = true;
            return;
        }
        self.git_refreshing = true;
        self.git_tool.update(cx, |t, cx| t.refresh(cx));
        self.history_tool.update(cx, |t, cx| t.refresh(cx));
        // The open files' line status (`editor.showLineStatus`), the Changed
        // Files tabs, and the blame columns that are open.
        let show = Self::settings(cx).editor_show_line_status();
        let docs: Vec<(Entity<Document>, PathBuf)> = self
            .documents
            .iter()
            .filter_map(|doc| Some((doc.clone(), doc.read(cx).path.clone()?)))
            .collect();
        let mut blames: Vec<(Entity<EditorView>, PathBuf)> = Vec::new();
        let tabs = self
            .panes
            .iter()
            .flat_map(|pane| &pane.tabs)
            .chain(self.docked.iter().map(|(_, tab)| tab));
        for tab in tabs {
            match &tab.view {
                TabView::Diff(view) => {
                    view.update(cx, |v, cx| {
                        if v.is_changed_files() {
                            v.set_documents(self.document_texts(cx), cx);
                        }
                        v.refresh(cx);
                    });
                }
                TabView::Editor(editor) if editor.read(cx).blame_shown() => {
                    if let Some(path) = editor.read(cx).path(cx) {
                        blames.push((editor.clone(), path));
                    }
                }
                _ => {}
            }
        }
        let doc_paths: Vec<PathBuf> = docs.iter().map(|(_, p)| p.clone()).collect();
        let blame_paths: Vec<PathBuf> = blames.iter().map(|(_, p)| p.clone()).collect();
        // The statuses shown: the new ones are compared with them, and
        // thrown away, off the main thread. With an untracked build folder
        // git lists every file in it, and comparing and freeing a map of
        // 277,000 paths on the main thread held the window 200 ms every
        // five seconds (`docs/fleet-probe.md`).
        let known = self.file_tree.read(cx).statuses();
        cx.spawn(async move |this, cx| {
            let (branch, statuses, conflicted, hunks, heads, blame_lines) = cx
                .background_spawn(async move {
                    // A stopped merge or rebase names the tag ("Merging",
                    // "Rebasing feature": the git probe's merge-01, rebase-01).
                    let branch = repo
                        .merge_state()
                        .map(|state| state.tag())
                        .or_else(|| repo.branch());
                    let statuses = repo.status();
                    // M10: the files git holds unmerged draw their marker blocks.
                    let conflicted: Vec<bool> = doc_paths
                        .iter()
                        .map(|path| {
                            statuses
                                .as_ref()
                                .is_ok_and(|s| s.get(path) == Some(&weep_git::Status::Conflict))
                        })
                        .collect();
                    // None: the same as shown.
                    let statuses = statuses.map(|s| (s != *known).then(|| Arc::new(s)));
                    drop(known);
                    let hunks: Vec<Vec<weep_git::Hunk>> = doc_paths
                        .iter()
                        .map(|path| {
                            if show {
                                repo.line_status(path).unwrap_or_default()
                            } else {
                                Vec::new()
                            }
                        })
                        .collect();
                    // HEAD's text of each, for the line status of unsaved
                    // edits (`document/line_status.rs`).
                    let heads: Vec<Option<Arc<str>>> = doc_paths
                        .iter()
                        .map(|path| match show {
                            true => repo.head_text(path).map(Arc::from),
                            false => None,
                        })
                        .collect();
                    let blame_lines: Vec<Option<Vec<weep_git::BlameLine>>> = blame_paths
                        .iter()
                        .map(|path| repo.blame(path).ok())
                        .collect();
                    (branch, statuses, conflicted, hunks, heads, blame_lines)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let branch = branch.map(SharedString::from);
                if branch != this.branch {
                    this.branch = branch;
                    cx.notify();
                }
                match statuses {
                    Ok(Some(statuses)) => {
                        let old = this
                            .file_tree
                            .update(cx, |tree, cx| tree.set_statuses(statuses, cx));
                        cx.background_spawn(async move { drop(old) }).detach();
                    }
                    Ok(None) => {}
                    Err(e) => eprintln!("weep: {e:#}"),
                }
                for ((((doc, _), hunks), conflicted), head) in
                    docs.into_iter().zip(hunks).zip(conflicted).zip(heads)
                {
                    doc.update(cx, |d, cx| {
                        d.set_head_text(head, cx);
                        d.set_hunks(hunks, cx);
                        d.set_merge_conflict(conflicted, cx);
                    });
                }
                for ((editor, _), blame) in blames.into_iter().zip(blame_lines) {
                    editor.update(cx, |e, cx| e.set_blame(blame, cx));
                }
                this.git_refreshing = false;
                if std::mem::take(&mut this.git_refresh_again) {
                    this.refresh_git(cx);
                }
            });
        })
        .detach();
    }

    /// The Changed Files tab when it was dropped on a panel.
    fn docked_changed_files(&self, cx: &App) -> Option<(EntityId, Entity<DiffView>)> {
        self.docked.iter().find_map(|(_, tab)| match &tab.view {
            TabView::Diff(view) if view.read(cx).is_changed_files() => {
                Some((tab.id(), view.clone()))
            }
            _ => None,
        })
    }

    /// The open Changed Files tab, if any (custom diffs are separate tabs).
    fn changed_files_tab(&self, cx: &App) -> Option<(usize, usize, Entity<DiffView>)> {
        for (p, pane) in self.panes.iter().enumerate() {
            for (ix, tab) in pane.tabs.iter().enumerate() {
                if let TabView::Diff(view) = &tab.view {
                    if view.read(cx).is_changed_files() {
                        return Some((p, ix, view.clone()));
                    }
                }
            }
        }
        None
    }

    /// The Changed Files tab (ninth pass), opened or activated, with
    /// `file`'s card open: the Git tool's row, the line-status popup's Diff,
    /// `git/interline-toolbar/show-diff` and `new-diff-tab-tool` all land here.
    pub(super) fn open_changed_files(&mut self, file: Option<PathBuf>, cx: &mut Context<Self>) {
        self.show_changed_files(file, false, cx);
    }

    fn show_changed_files(&mut self, file: Option<PathBuf>, preview: bool, cx: &mut Context<Self>) {
        self.begin_revision(cx);
        let preview_from = preview.then_some(ToolTab::single(Tool::Git));
        // The tab dropped on a panel is shown there: there is one.
        if let Some((id, view)) = self.docked_changed_files(cx) {
            if self.show_docked(id, preview_from, cx) {
                view.update(cx, |v, cx| v.show_changes(file, cx));
            }
        } else if let Some((p, ix, view)) = self.changed_files_tab(cx) {
            if self.activate_diff(p, ix, &view, preview_from, cx) {
                view.update(cx, |v, cx| v.show_changes(file, cx));
            }
        } else if self.can_show_from(preview_from, self.panes[self.active_pane].id) {
            let repo = self.repo.clone();
            let view = cx.new(|cx| DiffView::changed_files(repo, file, cx));
            self.show_diff_tab(view, preview, cx);
        }
    }

    /// Adds a diff view as a tab of the active split and shows it.
    pub(super) fn open_diff_tab(&mut self, view: Entity<DiffView>, cx: &mut Context<Self>) {
        self.show_diff_tab(view, false, cx);
    }

    // A preview must leave its list visible. Enter can replace the list.
    pub(super) fn can_show_from(&self, preview_from: Option<ToolTab>, target: usize) -> bool {
        let Some(tab) = preview_from else {
            return true;
        };
        if let Some(half) = self.panel_showing(tab) {
            return half.id != target;
        }
        self.hosted_tool(|t| *t == tab)
            .is_some_and(|(p, ix)| self.panes[p].active == Some(ix) && self.panes[p].id != target)
    }

    pub(super) fn show_diff_tab(
        &mut self,
        view: Entity<DiffView>,
        preview: bool,
        cx: &mut Context<Self>,
    ) {
        self.wire_diff_view(&view, cx);
        if !preview {
            self.focus_later(view.read(cx).focus_handle(cx), cx);
        }
        self.insert_tab(
            TabView::Diff(view),
            preview && Self::settings(cx).editor_preview_tab(),
            cx,
        );
    }

    pub(super) fn activate_diff(
        &mut self,
        p: usize,
        ix: usize,
        view: &Entity<DiffView>,
        preview_from: Option<ToolTab>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.can_show_from(preview_from, self.panes[p].id) {
            return false;
        }
        self.active_pane = p;
        self.panes[p].active = Some(ix);
        self.panes[p].scroll.scroll_to_item(ix);
        if preview_from.is_none() {
            self.panes[p].tabs[ix].preview = false;
            self.focus_later(view.read(cx).focus_handle(cx), cx);
        }
        self.after_activate(cx);
        true
    }

    /// M10: a diff view in place of tab `ix` of split `p` (a snapshot's tab
    /// read again), shown when `show`.
    pub(super) fn replace_diff_tab(
        &mut self,
        p: usize,
        ix: usize,
        view: Entity<DiffView>,
        show: bool,
        cx: &mut Context<Self>,
    ) {
        self.wire_diff_view(&view, cx);
        let Some(tab) = self.panes.get_mut(p).and_then(|pane| pane.tabs.get_mut(ix)) else {
            return;
        };
        tab.view = TabView::Diff(view.clone());
        if show {
            self.active_pane = p;
            self.panes[p].active = Some(ix);
            self.panes[p].scroll.scroll_to_item(ix);
            self.focus_later(view.read(cx).focus_handle(cx), cx);
            self.after_activate(cx);
        }
        cx.notify();
    }

    fn first_dirty_path(&self, matches: impl Fn(&Path) -> bool, cx: &App) -> Option<String> {
        self.documents.iter().find_map(|doc| {
            let d = doc.read(cx);
            let path = d.path.as_ref()?;
            (d.is_dirty() && matches(path)).then(|| path.display().to_string())
        })
    }

    fn stage_git_edit(&mut self, edit: &IndexEdit, cx: &mut Context<Self>) {
        if let Some(path) = self.first_dirty_path(|p| edit.reads_file(p), cx) {
            self.notify_error(
                "Unsaved changes",
                format!("Save {path} before staging. No changes were staged."),
                cx,
            );
            return;
        }
        self.git_tool
            .update(cx, |tool, cx| tool.stage(edit.clone(), cx));
    }

    /// What a diff tab's view asks of the workspace.
    pub(super) fn wire_diff_view(&mut self, view: &Entity<DiffView>, cx: &mut Context<Self>) {
        let view = view.clone();
        // A conflicted card asks whether the work tree's file has unsaved
        // edits in an editor before it writes over the file.
        let workspace = cx.entity().downgrade();
        view.update(cx, |v, cx| {
            if v.is_changed_files() {
                v.follow_amend(&self.git_tool, cx);
                v.set_documents(self.document_texts(cx), cx);
            }
            v.set_open_documents(Rc::new(move |path, cx| {
                let workspace = workspace.upgrade()?;
                workspace.read(cx).open_document_for(path, cx)
            }))
        });
        cx.subscribe(&view, |this, view, event: &DiffViewEvent, cx| match event {
            DiffViewEvent::Stage(edit) => this.stage_git_edit(edit, cx),
            DiffViewEvent::Changed => this.files_changed(cx),
            DiffViewEvent::Open(path)
                if view.read(cx).is_changed_files() || view.read(cx).revision_diff().is_some() =>
            {
                let edit = view.read(cx).git_edit(path);
                this.edit_git_file(edit, cx);
            }
            DiffViewEvent::Open(path) => this.edit_path(path, cx),
            DiffViewEvent::Revert(entry) => this.revert_entries(vec![entry.clone()], cx),
            DiffViewEvent::RevertChange { path, shown, text } => {
                this.revert_change_in_document(&view, path, shown, text, cx)
            }
            DiffViewEvent::Failed { title, message } => {
                this.notify_error(title, message.clone(), cx)
            }
            DiffViewEvent::MergeMenu {
                position,
                card,
                side,
            } => {
                let card = *card;
                let entries = view
                    .read(cx)
                    .merge_menu(card, *side)
                    .into_iter()
                    .map(|(label, enabled, act)| {
                        if !enabled {
                            return MenuEntry::disabled(label);
                        }
                        let view = view.clone();
                        MenuEntry::custom(label, move |_, cx| {
                            view.update(cx, |v, cx| v.merge_act(card, act, cx))
                        })
                    })
                    .collect();
                this.open_menu(entries, *position, None, cx);
            }
            DiffViewEvent::ContextMenu { position, text } => {
                this.diff_copy_menu(*position, text.clone(), cx)
            }
            DiffViewEvent::Copied(text) => this.remember_copied(text),
            DiffViewEvent::EditorMenu { editor, position } => {
                this.editor_context_menu(editor, *position, cx)
            }
        })
        .detach();
    }

    /// A change's "»" in the Changed Files tab: the file's document takes
    /// the reverted text in one edit (one undo step) and is left unsaved,
    /// with no dialog, as Fleet does (the git probe's hunk-05); a file no
    /// tab shows gets a document of its own, kept while it holds the edit.
    /// A document that holds another text than the card was built from is
    /// left alone, and the card follows it.
    fn revert_change_in_document(
        &mut self,
        view: &Entity<DiffView>,
        path: &Path,
        shown: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let doc = match self.open_document_for(path, cx) {
            Some(doc) => doc,
            None => {
                let Some(repo) = &self.repo else { return };
                let text = match repo.working_text(path) {
                    Ok(text) => text,
                    Err(err) => {
                        self.notify_error("Cannot revert change", format!("{err:#}"), cx);
                        view.update(cx, |v, cx| v.refresh(cx));
                        return;
                    }
                };
                if Self::big_file_size(path, cx).is_some()
                    || weep_db::datafile::is_binary_table_file(path)
                {
                    self.notify_error(
                        "Cannot revert change",
                        "This file is not editable as text.".into(),
                        cx,
                    );
                    return;
                }
                self.new_text_document(path, &text, cx)
            }
        };
        let editable = {
            let d = doc.read(cx);
            !d.is_read_only() && d.too_big().is_none()
        };
        let same = doc.read(cx).buffer.text() == shown.replace("\r\n", "\n");
        if editable && same {
            doc.update(cx, |d, cx| d.edit(cx, |buffer| buffer.set_text(text)));
        }
        let doc = doc.read(cx);
        let now = doc.is_dirty().then(|| doc.buffer.text());
        let path = path.to_path_buf();
        view.update(cx, |v, cx| v.set_document(path, now, cx));
    }

    /// Search and Changed Files follow the document once, even in a split.
    pub(super) fn tools_follow_document(&mut self, doc: &Entity<Document>, cx: &mut Context<Self>) {
        cx.subscribe(doc, |this, doc, event: &DocumentEvent, cx| {
            let Some(path) = doc.read(cx).path.clone() else {
                return;
            };
            match event {
                DocumentEvent::StatusChanged => return,
                DocumentEvent::Changed => this.search_text_changed(&path, cx),
                DocumentEvent::Saved => {
                    let name = path.file_name().and_then(|name| name.to_str());
                    if matches!(name, Some(".gitignore" | ".ignore")) {
                        this.refresh_searches(cx);
                    }
                }
            }
            let Some(view) = this.live_diff(cx) else {
                return;
            };
            let doc = doc.read(cx);
            let text = doc.is_dirty().then(|| doc.buffer.text());
            view.update(cx, |v, cx| {
                v.set_document(path, text, cx);
                if matches!(event, DocumentEvent::Saved) {
                    v.refresh(cx);
                }
            });
        })
        .detach();
    }

    fn live_diff(&self, cx: &App) -> Option<Entity<DiffView>> {
        self.changed_files_tab(cx)
            .map(|(_, _, v)| v)
            .or_else(|| self.docked_changed_files(cx).map(|(_, v)| v))
    }

    fn search_text_changed(&self, path: &Path, cx: &mut Context<Self>) {
        for search in self.searches.values() {
            search.update(cx, |tool, cx| tool.file_edited(path, cx));
        }
    }

    pub(super) fn tools_forget_document(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.search_text_changed(&path, cx);
        if let Some(view) = self.live_diff(cx) {
            view.update(cx, |v, cx| v.set_document(path, None, cx));
        }
    }

    fn document_texts(&self, cx: &App) -> HashMap<PathBuf, String> {
        self.documents
            .iter()
            .filter_map(|d| {
                let d = d.read(cx);
                let path = d.path.as_ref()?;
                d.is_dirty().then(|| (path.clone(), d.buffer.text()))
            })
            .collect()
    }

    /// The diff's one-row menu (ninth pass): "Copy Ctrl+C" with the row's text.
    fn diff_copy_menu(&mut self, position: Point<Pixels>, text: String, cx: &mut Context<Self>) {
        let workspace = cx.entity().downgrade();
        let entry = MenuEntry::Item(MenuItem {
            label: "Copy".into(),
            shortcut: hint_for(cx, "copy")
                .or_else(|| Some(crate::keymap::chord_text("Ctrl+C", "cmd-c")))
                .map(Into::into),
            action: Box::new(PopupCancel),
            enabled: true,
            on_select: Some(Rc::new(move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                workspace
                    .update(cx, |this, _| this.remember_copied(&text))
                    .ok();
            })),
            icon: None,
            extra: Default::default(),
        });
        self.open_menu(vec![entry], position, None, cx);
    }

    /// `git/interline-toolbar/show-diff`: the Changed Files tab on the active file.
    pub(super) fn git_show_diff(
        &mut self,
        _: &GitShowDiff,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let file = self.target_file(window, cx);
        self.open_changed_files(file, cx);
    }

    /// `new-diff-tab-tool`: the Changed Files tab.
    pub(super) fn new_diff_tab(&mut self, _: &NewDiffTab, _: &mut Window, cx: &mut Context<Self>) {
        self.open_changed_files(None, cx);
    }

    /// `diff/two-files`: the two files selected in the Files tool, side by side.
    pub(super) fn diff_two_files(
        &mut self,
        _: &DiffTwoFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let files = self.target_files(window, cx);
        let [a, b] = files.as_slice() else {
            self.notify_error(
                "Compare Two Files",
                "Select two files in the Files tool first.".to_string(),
                cx,
            );
            return;
        };
        let name = |p: &Path| {
            p.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        };
        let old = std::fs::read_to_string(a).unwrap_or_default();
        let new = std::fs::read_to_string(b).unwrap_or_default();
        let title = format!("{} vs {}", name(a), name(b));
        let source = DiffSource::texts(title.clone(), Some(b.clone()), old, new);
        let view = cx.new(|cx| DiffView::custom(title, vec![source], cx));
        self.open_diff_tab(view, cx);
    }

    /// `diff/with-clipboard`: the active file against the clipboard's text.
    pub(super) fn diff_with_clipboard(
        &mut self,
        _: &DiffWithClipboard,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.active_editor().cloned() else {
            return;
        };
        let Some(clipboard) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.notify_error(
                "Compare with Clipboard",
                "The clipboard holds no text.".to_string(),
                cx,
            );
            return;
        };
        let (name, text, path) = {
            let doc = editor.read(cx).document.read(cx);
            (doc.title(), doc.buffer.text(), doc.path.clone())
        };
        let title = format!("Clipboard vs {name}");
        let source = DiffSource::texts(title.clone(), path, clipboard, text);
        let view = cx.new(|cx| DiffView::custom(title, vec![source], cx));
        self.open_diff_tab(view, cx);
    }

    fn toggle_file_blame(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.open_path(path.to_owned(), false, cx);
        let Some(editor) = self.editor_for_path(path, cx) else {
            return;
        };
        if editor.read(cx).document.read(cx).too_big().is_some() {
            return;
        }
        self.focus_later(editor.read(cx).focus_handle(cx), cx);
        self.toggle_blame(editor, cx);
    }

    /// `git/toggle-blame`: the blame column on the active editor.
    pub(super) fn git_toggle_blame(
        &mut self,
        _: &GitToggleBlame,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.active_editor().cloned() else {
            return;
        };
        self.toggle_blame(editor, cx);
    }

    /// The blame column on or off on `editor` (`git/toggle-blame`, and
    /// M12's author entry in code vision).
    pub(super) fn toggle_blame(&mut self, editor: Entity<EditorView>, cx: &mut Context<Self>) {
        if editor.read(cx).blame_shown() {
            editor.update(cx, |e, cx| e.set_blame(None, cx));
            return;
        }
        let (Some(repo), Some(path)) = (self.repo.clone(), editor.read(cx).path(cx)) else {
            return;
        };
        match repo.blame(&path) {
            Ok(lines) => editor.update(cx, |e, cx| e.set_blame(Some(lines), cx)),
            Err(e) => self.notify_error("Blame", format!("{e:#}"), cx),
        }
    }

    /// `git/push`, after `git.push.confirm`'s dialog.
    pub(super) fn git_push(&mut self, _: &GitPush, _: &mut Window, cx: &mut Context<Self>) {
        if self.repo.is_none() {
            return;
        }
        if self.git_tool.read(cx).needs_first_commit() {
            self.notify(
                Level::Info,
                "Git Push",
                Some("Create the first commit before pushing this branch.".into()),
                cx,
            );
            return;
        }
        if !self.git_tool.read(cx).can_push() {
            return;
        }
        if let Some(row) = self.git_tool.read(cx).publish_branch().cloned() {
            self.push_branch_row(row, cx);
        } else if let Some(branch) = self.sync_branch(cx) {
            self.start_push(super::push::Push::Current(branch), cx);
        }
    }

    /// `git/pull`.
    pub(super) fn git_pull(&mut self, _: &GitPull, _: &mut Window, cx: &mut Context<Self>) {
        self.pull_current(false, cx);
    }

    pub(super) fn begin_git_command(&mut self, cx: &mut Context<Self>) -> bool {
        if self
            .git_tool
            .update(cx, |tool, cx| tool.begin_exclusive(cx))
        {
            return true;
        }
        self.notify_error(
            "Git is busy",
            "Wait for the current Git operation to finish.".into(),
            cx,
        );
        false
    }

    pub(super) fn end_git_command(&mut self, cx: &mut Context<Self>) {
        self.git_tool.update(cx, |tool, cx| tool.end_exclusive(cx));
    }

    /// Runs a git command off the main thread, then shows its report as a
    /// notification and in the Git tool, and reads git again.
    pub(super) fn run_git(
        &mut self,
        what: &'static str,
        op: impl FnOnce(&weep_git::Repo) -> anyhow::Result<String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        if !self.begin_git_command(cx) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { op(&repo).map_err(|e| format!("{e:#}")) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.end_git_command(cx);
                this.report_git(what, result, cx);
            });
        })
        .detach();
    }

    pub(super) fn report_git(
        &mut self,
        what: &'static str,
        result: Result<String, String>,
        cx: &mut Context<Self>,
    ) {
        match &result {
            Ok(report) => {
                let message = Some(report.clone()).filter(|r| !r.is_empty());
                self.notify(Level::Info, what, message, cx);
            }
            Err(e) => self.notify_error(&format!("{what} failed"), e.clone(), cx),
        }
        self.git_tool.update(cx, |t, cx| t.report(result, cx));
        self.files_changed(cx);
    }

    /// `git/revert`: the target files' changes, after `git.revert.confirm`'s dialog.
    pub(super) fn git_revert(
        &mut self,
        _: &GitRevert,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tree = self.file_tree.read(cx);
        let targets = if tree.focus_handle(cx).contains_focused(window, cx) {
            self.without_root(tree.selected_targets(), cx)
        } else {
            self.target_file(window, cx)
                .map(|path| FileTarget {
                    path,
                    is_dir: false,
                })
                .into_iter()
                .collect()
        };
        self.revert_targets(targets, cx);
    }

    fn without_root(&self, mut targets: Vec<FileTarget>, cx: &App) -> Vec<FileTarget> {
        let root = self.file_tree.read(cx).root_path();
        targets.retain(|t| t.path != root);
        targets
    }

    fn revert_targets(&mut self, files: Vec<FileTarget>, cx: &mut Context<Self>) {
        if files.is_empty() {
            return;
        }
        self.prepare_revert(
            move |repo| {
                Ok(repo
                    .status_entries()?
                    .into_iter()
                    .filter(|e| files.iter().any(|f| f.contains(&e.path)))
                    .collect())
            },
            cx,
        );
    }

    pub(super) fn revert_entries(&mut self, entries: Vec<StatusEntry>, cx: &mut Context<Self>) {
        self.prepare_revert(move |_| Ok(entries), cx);
    }

    fn prepare_revert(
        &mut self,
        select: impl FnOnce(&weep_git::Repo) -> anyhow::Result<Vec<StatusEntry>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        if !self.begin_git_command(cx) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let plan = cx
                .background_spawn(async move {
                    let entries = select(&repo)?;
                    if entries.is_empty() {
                        return Ok(None);
                    }
                    repo.prepare_revert(entries).map(Some)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.end_git_command(cx);
                match plan {
                    Ok(Some(plan)) if this.dialog.is_none() => this.ask_revert(plan, cx),
                    Ok(_) => {}
                    Err(e) => this.notify_error("Cannot revert", format!("{e:#}"), cx),
                }
            });
        })
        .detach();
    }

    fn ask_revert(&mut self, plan: weep_git::RevertPlan, cx: &mut Context<Self>) {
        let entries = plan.entries();
        let mixed = entries.iter().any(|e| e.staged && e.unstaged);
        if !mixed && !Self::settings(cx).git_revert_confirm() {
            self.do_revert(plan, cx);
            return;
        }
        let question = if entries.len() == 1 {
            let name = entries[0]
                .path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            format!("`{name}`")
        } else {
            format!("{} files", entries.len())
        };
        let buttons = vec![
            DialogButton::dangerous("Revert"),
            DialogButton::secondary("Cancel"),
        ];
        if mixed {
            self.confirm(
                "Git Revert".into(),
                Some(format!("Discard both staged and unstaged changes in {question}?").into()),
                buttons,
                cx,
                move |this, choice, cx| {
                    if choice == 0 {
                        this.do_revert(plan, cx);
                    }
                },
            );
            return;
        }
        self.confirm_checked(
            "Git Revert".into(),
            Some(format!("Do you want to revert changes in {question}?").into()),
            buttons,
            cx,
            move |this, choice, never_ask, cx| {
                if choice == 0 {
                    if never_ask {
                        crate::settings::set_value("git.revert.confirm", false.into(), cx);
                    }
                    this.do_revert(plan, cx);
                }
            },
        );
    }

    fn do_revert(&mut self, plan: weep_git::RevertPlan, cx: &mut Context<Self>) {
        let paths: std::collections::HashSet<_> = plan
            .entries()
            .iter()
            .flat_map(|e| std::iter::once(&e.path).chain(&e.old_path))
            .cloned()
            .collect();
        if let Some(path) = self.first_dirty_path(|p| paths.contains(p), cx) {
            self.notify_error(
                "Unsaved changes",
                format!("Save or discard the edits in {path} before reverting."),
                cx,
            );
            return;
        }
        if !self.begin_git_command(cx) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { plan.apply() }).await;
            let _ = this.update(cx, |this, cx| {
                this.end_git_command(cx);
                if let Err(e) = result {
                    this.notify_error("Revert failed", format!("{e:#}"), cx);
                }
                // A multi-file operation can stop after an earlier path succeeded.
                for doc in this.documents.clone() {
                    let path = doc.read(cx).path.clone();
                    if path.is_some_and(|p| paths.contains(&p)) {
                        doc.update(cx, |d, cx| {
                            d.check_file(cx);
                            if d.disk_changed() {
                                d.note_disk_change(cx);
                            }
                        });
                    }
                }
                this.files_changed(cx);
            });
        })
        .detach();
    }

    /// `git/history/jump-to-tool`: the History tool.
    pub(super) fn git_history_jump_to_tool(
        &mut self,
        _: &GitHistoryJumpToTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_tool(tool_side(Tool::History), Tool::History, window, cx);
        let handle = self.history_tool.read(cx).focus_handle(cx);
        handle.focus(window, cx);
    }

    /// The Git tool's options button (M10 diff forms, Fleet's tool-01,
    /// -03, -04): a secondary "Group by" header, "Directory" and, under a
    /// separator, "Amend Commit", each with a check while on.
    pub(super) fn git_option(
        label: &'static str,
        on: bool,
        cx: &App,
        run: impl Fn(&mut App) + 'static,
    ) -> MenuEntry {
        let mut entry = MenuEntry::custom(label, move |_, cx| run(cx));
        if let MenuEntry::Item(item) = &mut entry {
            item.icon = Some(crate::menu::MenuIcon {
                path: "weep/check".into(),
                color: if on {
                    cx.global::<crate::theme::Theme>().icon_primary
                } else {
                    gpui::transparent_black()
                },
                glyph: if on { "✓" } else { " " },
            });
        }
        entry
    }

    fn show_git_options(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let anchor = self.git_tool.read(cx).options_anchor();
        let menu = cx.new(|cx| {
            ContextMenu::options(&self.git_tool, at, Some(anchor), Self::git_options, cx)
        });
        self.show_menu(menu, cx);
    }

    fn git_options(model: Entity<GitTool>, cx: &App) -> Vec<MenuEntry> {
        let options = &model.read(cx).options;
        let grouped = options.group_by_directory;
        let amend = options.amending();
        let tool = model.clone();
        let group = Self::git_option("Directory", grouped, cx, move |cx| {
            tool.update(cx, |t, cx| t.set_group_by_directory(!grouped, cx))
        });
        let tool = model.clone();
        let mut amend_row = Self::git_option("Amend Commit", amend, cx, move |cx| {
            tool.update(cx, |t, cx| t.set_amend(!amend, cx))
        });
        if let MenuEntry::Item(item) = &mut amend_row {
            item.enabled = model.read(cx).can_toggle_amend();
        }
        vec![
            MenuEntry::disabled("Group by"),
            group,
            MenuEntry::Separator,
            amend_row,
        ]
    }

    /// `git/commit/jump-to-tool`: the Git tool with its message field focused.
    pub(super) fn git_commit_jump_to_tool(
        &mut self,
        _: &GitCommitJumpToTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_tool(tool_side(Tool::Git), Tool::Git, window, cx);
        let handle = self.git_tool.read(cx).focus_handle(cx);
        handle.focus(window, cx);
    }

    /// `git/file-history`: the History tool filtered to the active file.
    pub(super) fn git_file_history(
        &mut self,
        _: &GitFileHistory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_file_history(self.target_file(window, cx), window, cx);
    }

    fn show_file_history(
        &mut self,
        file: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.history_tool.update(cx, |t, cx| t.set_file(file, cx));
        self.choose_tool(tool_side(Tool::History), Tool::History, window, cx);
    }

    /// The branch tag's menu (ninth pass): "+ Create New Branch..."
    /// (`git/new-branch`), then every local branch, the current one with a
    /// dot and its counts against the upstream; a row checks its branch out.
    pub(super) fn show_branches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.repo.is_none() {
            return;
        }
        let position = self.branch_anchor.position(window, cx);
        self.branches_menu(position, cx);
        self.menu_button = Some(crate::toolbar::Button::Branch);
    }

    /// The branches menu at a position (the Git tool's branch chip opens it
    /// too): Fleet's rows, `workspace/branch_menu.rs`. While a merge or a
    /// rebase is stopped the menu is one row, "Resolve Conflicts..."
    /// (merge-13).
    fn branches_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        use super::branch_menu::BranchMenu;
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let menu = cx.new(|cx| ContextMenu::loading("Loading branches…", position, cx));
        let id = menu.entity_id();
        self.show_menu(menu, cx);
        cx.spawn(async move |this, cx| {
            let (root, result) = cx
                .background_spawn(async move {
                    let result = BranchMenu::load(&repo);
                    (repo.root, result)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(menu) = this.menu.as_ref().filter(|m| m.entity_id() == id) else {
                    return;
                };
                let entries = match result {
                    _ if this.repo.as_ref().is_none_or(|repo| repo.root != root) => {
                        vec![MenuEntry::disabled("Repository changed")]
                    }
                    BranchMenu::ResolveConflicts => {
                        let weak = cx.weak_entity();
                        vec![MenuEntry::custom(
                            "Resolve Conflicts...",
                            move |window, cx| {
                                let _ =
                                    weak.update(cx, |this, cx| this.resolve_conflicts(window, cx));
                            },
                        )]
                    }
                    BranchMenu::Branches { local, remote } => {
                        this.branch_tag_rows(&local, remote, cx)
                    }
                    BranchMenu::Failed(error) => {
                        eprintln!("weep: {error}");
                        vec![MenuEntry::disabled("Cannot load branches")]
                    }
                };
                menu.update(cx, |menu, cx| menu.finish_loading(entries, cx));
            });
        })
        .detach();
    }

    /// Fleet's toast after a checkout (branch-11): a green check, "Checked
    /// out feature successfully" over git's own line.
    pub(super) fn report_checkout(
        &mut self,
        name: &str,
        result: Result<String, String>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(report) => {
                self.branch = Some(name.to_string().into());
                self.notify(
                    Level::Success,
                    format!("Checked out {name} successfully"),
                    Some(report).filter(|r| !r.is_empty()),
                    cx,
                );
            }
            Err(e) => self.notify_error("Cannot check out branch", git_sentence(&e), cx),
        }
        self.files_changed(cx);
    }

    /// The Merging tag's "Resolve Conflicts...": the Git tool with its
    /// commit field focused, its "Resolve conflicts" rows in view, as
    /// Fleet's row opens it (merge-editor shots `tag-01`, `tag-02`; Fleet
    /// opened a second Git tab for it, WEEP selects its one Git tool).
    fn resolve_conflicts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.git_commit_jump_to_tool(&GitCommitJumpToTool, window, cx);
    }

    /// `git/new-branch`, the branch menu's "Create New Branch...": Fleet's
    /// prompt "Create branch and checkout" (branch-04).
    pub(super) fn git_new_branch(
        &mut self,
        _: &GitNewBranch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repo) = self.repo.clone() else {
            self.notify_error(
                "Cannot create branch",
                "This folder is not in a Git repository".to_string(),
                cx,
            );
            return;
        };
        let from = BranchStart::Current(repo.branch().unwrap_or_else(|| "HEAD".to_string()));
        self.open_prompt(PromptKind::NewBranch { from }, "", Vec::new(), window, cx);
    }

    pub(super) fn git_branches(
        &mut self,
        _: &GitBranches,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_branches(window, cx);
    }

    /// What keeps the branch prompt open: nothing typed, or a name that
    /// exists ("Branch 'feature' already exists", branch-09). A name git
    /// would refuse is not an error in Fleet: it is made into one git
    /// takes ("bad name.." became `bad_name_`, branch-07).
    pub(super) fn branch_name_error(&self, typed: &str) -> Option<String> {
        let repo = self.repo.as_ref()?;
        let name = weep_git::sanitize_branch_name(typed);
        if name.is_empty() {
            // Fleet's answer to an empty field was not shot; the prompt
            // stays as it is.
            return Some("Enter branch name".to_string());
        }
        repo.branch_exists(&name)
            .then(|| format!("Branch '{name}' already exists"))
    }

    /// The prompt's name made a branch from the current one and checked
    /// out; Fleet's toast follows ("Checked out f successfully" over
    /// "Switched to a new branch 'f'"). What git still refuses is a
    /// notification with its sentence. Made from another branch than the
    /// current one ("New Branch from 'x'", M10 branch-menu lane), it starts
    /// at that branch.
    pub(super) fn create_branch(
        &mut self,
        name: String,
        from: BranchStart,
        cx: &mut Context<Self>,
    ) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        if name.is_empty() {
            return;
        }
        if !matches!(&from, BranchStart::Current(_))
            && self.has_unsaved_git_edits("Cannot create branch", cx)
        {
            return;
        }
        if !self.begin_git_command(cx) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let made = name.clone();
            let result = cx
                .background_spawn(async move {
                    match from {
                        BranchStart::Current(_) => repo.create_branch(&made),
                        BranchStart::Branch(name) => repo.create_branch_from(&made, &name),
                        BranchStart::Commit { id, .. } => repo.create_branch_at(&made, &id),
                    }
                    .map_err(|e| format!("{e:#}"))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.end_git_command(cx);
                match result {
                    Ok(report) => this.report_checkout(&name, Ok(report), cx),
                    Err(e) => {
                        this.notify_error("Cannot create branch", git_sentence(&e), cx);
                        this.refresh_git(cx);
                    }
                }
            });
        })
        .detach();
    }

    /// `git.autoFetch`: a `git fetch` every `git.fetchInterval` minutes, off
    /// the main thread, counted on the disk poll's seconds.
    fn auto_fetch(&mut self, cx: &mut Context<Self>) {
        let settings = Self::settings(cx);
        if !settings.git_auto_fetch() {
            return;
        }
        let every = (settings.git_fetch_interval_min() * 60.).round().max(1.) as u32;
        if !self.disk_ticks.is_multiple_of(every) {
            return;
        }
        let Some(repo) = self.repo.clone() else {
            return;
        };
        cx.background_spawn(async move {
            if let Err(e) = repo.fetch() {
                eprintln!("weep: {e:#}");
            }
        })
        .detach();
    }

    /// Starts the once-a-second look at the open files' modification times.
    pub(super) fn watch_disk(&mut self, cx: &mut Context<Self>) {
        self.disk_poll = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(1))
                .await;
            if this.update(cx, |ws, cx| ws.check_disk(cx)).is_err() {
                break;
            }
        }));
    }

    /// A file changed under an open document: reloaded when the document is
    /// clean, else the editor shows Fleet's banner with Overwrite and Reload.
    /// Files created, deleted or renamed by another program show in the tree
    /// and Goto (`watch_folders`).
    fn check_disk(&mut self, cx: &mut Context<Self>) {
        self.disk_ticks = self.disk_ticks.wrapping_add(1);
        // A poll that finds the last refresh still reading skips its turn.
        if self.disk_ticks.is_multiple_of(5) && !self.git_refreshing {
            self.refresh_git(cx);
        }
        self.auto_fetch(cx);
        self.watch_folders(cx);
        self.watch_files(cx); // the files the servers watch through WEEP
        self.http_watch_environments(cx); // the HTTP client's environment files
        self.check_manifests(cx); // the "ide" corner's Reload Projects
        self.refresh_authors(cx); // M12
        let mut changed = false;
        for doc in self.documents.clone() {
            // M10: gone from disk or back, writable or not (`file_states.rs`).
            changed |= doc.update(cx, |d, cx| d.check_file(cx));
            if doc.read(cx).disk_changed() {
                doc.update(cx, |d, cx| d.note_disk_change(cx));
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }

    /// "File has been changed on disk": the pill over the editor, Overwrite
    /// saving the document's text, Reload taking the disk's.
    pub(super) fn render_banner(
        &self,
        editor: Entity<EditorView>,
        theme: &Theme,
        m: &Metrics,
    ) -> impl IntoElement {
        let theme = theme.clone();
        let m = *m;
        crate::skin::with_window(move |_, cx| {
            if crate::skin::Skin::current(cx) == crate::skin::Skin::Tui {
                Self::banner_tui(editor, &theme, &m, crate::skin::Cell::current(cx))
            } else {
                Self::banner_fleet(editor, &theme, &m).into_any_element()
            }
        })
    }

    fn banner_save(editor: &Entity<EditorView>, cx: &mut App) {
        editor.update(cx, |e, cx| {
            if let Err(err) = e.save(cx) {
                eprintln!("weep: cannot save: {err:#}");
            }
        });
    }

    fn banner_reload(editor: &Entity<EditorView>, cx: &mut App) {
        editor.update(cx, |e, cx| {
            e.document.update(cx, |d, cx| {
                if let Err(err) = d.reload_from_disk(cx) {
                    eprintln!("weep: cannot reload: {err:#}");
                }
            });
        });
    }

    /// The banner in the tui skin: a box of three rows a row under the
    /// island's top edge, the message and two buttons on whole cells.
    fn banner_tui(
        editor: Entity<EditorView>,
        theme: &Theme,
        m: &Metrics,
        cell: crate::skin::Cell,
    ) -> AnyElement {
        const TEXT: &str = "File has been changed on disk";
        let overwrite = editor.clone();
        let reload = editor;
        let cols = 2 + 1 + TEXT.len() + 2 + "[ Overwrite ]".len() + 1 + "[ Reload ]".len() + 1;
        let body = div()
            .size_full()
            .px(px(cell.w))
            .flex()
            .whitespace_nowrap()
            .text_color(theme.text_primary)
            .child(div().flex_1().child(TEXT))
            .child(
                crate::skin::button("banner-overwrite", "Overwrite", true, theme, cell)
                    .on_click(move |_, _, cx| Self::banner_save(&overwrite, cx)),
            )
            .child(div().w(px(cell.w)))
            .child(
                crate::skin::button("banner-reload", "Reload", true, theme, cell)
                    .on_click(move |_, _, cx| Self::banner_reload(&reload, cx)),
            )
            .into_any_element();
        div()
            .absolute()
            .top(px(cell.h))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                crate::skin::boxed(
                    cell,
                    cols,
                    3,
                    Vec::new(),
                    Vec::new(),
                    body,
                    theme.popup_bg,
                    theme.warning,
                    theme,
                    *m,
                )
                .occlude(),
            )
            .into_any_element()
    }

    /// Fleet's banner (the reference).
    fn banner_fleet(editor: Entity<EditorView>, theme: &Theme, m: &Metrics) -> impl IntoElement {
        let overwrite = editor.clone();
        let reload = editor;
        let button = |id: &'static str, label: &'static str| {
            crate::dialog::button(
                id,
                label.into(),
                crate::dialog::ButtonKind::Primary,
                false,
                theme,
                m,
            )
            .h(px(m.banner_button_height))
            .border_0()
            .px(px(m.banner_button_pad_x))
        };
        div()
            .absolute()
            .top(px(m.banner_top))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .h(px(m.banner_height))
                    .pl(px(m.banner_pad_left))
                    .pr(px(m.banner_pad_right))
                    .flex()
                    .items_center()
                    .gap(px(m.banner_gap))
                    .rounded(px(m.popup_radius))
                    .border_1()
                    .border_color(theme.popup_border)
                    .bg(theme.popup_bg)
                    .map(|d| theme.ui_text(d))
                    .text_color(theme.text_primary)
                    .shadow(vec![BoxShadow {
                        color: theme.shadow_medium,
                        offset: point(px(0.), px(m.popup_shadow_offset_y)),
                        blur_radius: px(m.popup_shadow_blur),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .child("File has been changed on disk")
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(m.banner_button_gap))
                            .child(button("banner-overwrite", "Overwrite").on_click(
                                move |_, _, cx| {
                                    overwrite.update(cx, |e, cx| {
                                        if let Err(err) = e.save(cx) {
                                            eprintln!("weep: cannot save: {err:#}");
                                        }
                                    });
                                },
                            ))
                            .child(button("banner-reload", "Reload").on_click(move |_, _, cx| {
                                reload.update(cx, |e, cx| {
                                    e.document.update(cx, |d, cx| {
                                        if let Err(err) = d.reload_from_disk(cx) {
                                            eprintln!("weep: cannot reload: {err:#}");
                                        }
                                    });
                                });
                            })),
                    ),
            )
    }

    /// A tab's menu (batch 7): Close, Close Other Tabs, Close All Tabs, Close
    /// Saved Tabs, Split Right, Open In ›. Fleet's Split Down and Pin wait
    /// for vertical splits and pinned tabs.
    fn tab_menu(cx: &App) -> Vec<MenuEntry> {
        let mut entries = Self::entries(
            &[
                "Close=close-tab",
                "tabs/close-other-tabs",
                "tabs/close-all-tabs",
                "tabs/close-saved-tabs",
                "-",
                "split-right",
                "-",
            ],
            cx,
        );
        entries.push(Self::open_in_submenu(cx));
        entries
    }

    /// The editor's menu (batch 7): Quick Fixes..., then Refactor ›, Go To ›,
    /// Reformat Code, then Git ›, then Cut, Copy, Paste (Fleet's AI Actions
    /// and Plugins rows are out of scope). The Refactor and Go To rows'
    /// contents are estimates (M7).
    fn editor_menu(cx: &App) -> Vec<MenuEntry> {
        let mut entries = Self::entries(&["quick-fixes", "-"], cx);
        entries.push(MenuEntry::submenu(
            "Refactor",
            Self::entries(&["rename", "-", "optimize-imports"], cx),
        ));
        entries.push(MenuEntry::submenu(
            "Go To",
            Self::entries(
                &[
                    "go-to-declaration",
                    "go-to-type-declaration",
                    "find-usages",
                    "-",
                    "goto/line",
                    "goto/file",
                    "goto/symbol",
                    "show-file-symbols",
                    "-",
                    "goto/everything",
                ],
                cx,
            ),
        ));
        entries.extend(Self::entries(&["reformat-code", "-"], cx));
        entries.push(MenuEntry::submenu("Git", Self::git_menu(cx)));
        entries.extend(Self::entries(&["-", "cut", "copy", "paste"], cx));
        entries
    }

    /// macOS: the menu bar as Fleet's, the application menu then the main
    /// menu's nine submenus, set when this window takes the focus (the Git
    /// rows' greying follows the repository then). The bar does not know
    /// the focus when a row is chosen, so no row greys by it, and it lists
    /// no recent workspace or window: a bar row runs an action, and those
    /// rows run closures.
    pub(super) fn set_native_menus(&self, cx: &mut App) {
        let mut menus = vec![crate::app_menu()];
        let mut state = self.main_menu_state(None, cx);
        state.recents = self.main_menu_recents();
        let rows = crate::main_menu::rows(&state);
        for entry in Self::menu_rows(rows, &state, None, cx) {
            if let MenuEntry::Submenu { label, entries, .. } = entry {
                menus.push(gpui::Menu::new(label).items(crate::menu::native_items(&entries)));
            }
        }
        cx.set_menus(menus);
    }

    /// The main menu: Fleet's nine submenus (`main_menu.rs`) in `state`;
    /// `windows` are the Window menu's windows, in `state.windows`' order.
    fn main_menu(
        &self,
        state: &MainMenuState,
        windows: &[AnyWindowHandle],
        cx: &App,
    ) -> Vec<MenuEntry> {
        Self::menu_rows(crate::main_menu::rows(state), state, Some(windows), cx)
    }

    /// `rows` as entries; with no `windows` (macOS's bar) without the rows
    /// that run closures, the recent workspaces and the windows.
    fn menu_rows(
        rows: Vec<MainMenuRow>,
        state: &MainMenuState,
        windows: Option<&[AnyWindowHandle]>,
        cx: &App,
    ) -> Vec<MenuEntry> {
        rows.into_iter()
            .filter_map(|row| match row {
                MainMenuRow::Action { label, id, live } => {
                    let mut entry = MenuEntry::labelled(label, id, cx)?;
                    if let MenuEntry::Item(item) = &mut entry {
                        item.enabled = live;
                    }
                    Some(entry)
                }
                MainMenuRow::Off(label) => {
                    let mut entry = MenuEntry::disabled(label);
                    if let (MenuEntry::Item(item), Some(chord)) =
                        (&mut entry, crate::main_menu::off_chord(label))
                    {
                        item.shortcut = Some(chord.into());
                    }
                    Some(entry)
                }
                MainMenuRow::Separator => Some(MenuEntry::Separator),
                MainMenuRow::Submenu(label, rows) => Some(MenuEntry::submenu(
                    label,
                    Self::menu_rows(rows, state, windows, cx),
                )),
                // A recent workspace opens in a window of its own, as Recent
                // Workspaces in Goto opens it.
                MainMenuRow::Recent(i) => {
                    windows?;
                    let recent = state.recents.get(i)?;
                    let root = recent.root.clone();
                    let mut entry = MenuEntry::custom(recent.name.clone(), move |_, cx| {
                        let root = root.clone();
                        cx.defer(move |cx| {
                            crate::open_workspace_window(root, Vec::new(), false, (1280., 800.), cx)
                        });
                    });
                    // The path over the row: beside the name it widens the
                    // menu past the window's half.
                    if let Some(extra) = entry.extra_mut() {
                        extra.tooltip = Some(recent.path.clone().into());
                    }
                    Some(entry)
                }
                MainMenuRow::Window(i) => {
                    let handle = *windows?.get(i)?;
                    let label = state.windows.get(i)?.clone();
                    Some(MenuEntry::custom(label, move |_, cx| {
                        cx.defer(move |cx| {
                            let _ = handle.update(cx, |_, window, _| window.activate_window());
                        });
                    }))
                }
            })
            .collect()
    }

    /// What the main menu's greying reads (`main_menu::MenuState`): with
    /// `window`, whether an editor has the focus there.
    fn main_menu_state(&self, window: Option<&Window>, cx: &App) -> MainMenuState {
        let editor = self.active_editor();
        let focused = window.map(|window| {
            editor.is_some_and(|e| e.read(cx).focus_handle(cx).contains_focused(window, cx))
        });
        // The editor the rows act in: the focused one, or the active one
        // where the focus is not known.
        let acting = editor.filter(|_| focused != Some(false));
        let (can_undo, can_redo) = acting.map_or((false, false), |e| e.read(cx).can_undo_redo(cx));
        let tests = self.rust_tools.tests.read(cx);
        MainMenuState {
            editor: focused,
            can_undo,
            can_redo,
            soft_wrap: acting.map(|e| e.read(cx).soft_wraps()),
            paste_history: !self.clipboard_history.is_empty(),
            split: self.panes.len() > 1,
            splits: self.panes.len() > 2,
            ran: !self.runs.is_empty() || tests.can_rerun(),
            running: tests.running() || self.runs.iter().any(|(_, v)| v.read(cx).running(cx)),
            debugging: !crate::debugger::Debugger::global(cx)
                .read(cx)
                .live(cx)
                .is_empty(),
            git: self.main_git_state(cx),
            recents: Vec::new(),
            windows: Vec::new(),
        }
    }

    /// Open Recent's rows: Recent Workspaces' list, each under its name,
    /// less this window's workspace (Fleet's menu leaves it out, the
    /// 2026-12-18 verification pass).
    fn main_menu_recents(&self) -> Vec<crate::main_menu::Recent> {
        let home = crate::open_path::home();
        super::workspace_menu::recent_rows(
            &Layout::recent_workspaces(),
            &self.root,
            &Layout::workspace_names(),
            home.as_deref(),
        )
        .into_iter()
        .map(|row| crate::main_menu::Recent {
            name: row.name,
            path: row.path,
            root: row.root,
        })
        .collect()
    }

    /// The Window menu's row for this window (`main_menu::window_label`):
    /// the tool holding the focus, else the active tab.
    fn window_menu_label(&self, window: &Window, cx: &App) -> String {
        let tool = Side::ALL.into_iter().find_map(|side| {
            let panel = self.panel(side);
            let half = panel
                .halves
                .iter()
                .find(|h| panel.open && h.focus_handle.contains_focused(window, cx))?;
            half.tools
                .get(half.active)
                .map(|t| t.tool.label().to_string())
        });
        let tab = self
            .docked_active
            .and_then(|id| self.docked_tab(id))
            .or_else(|| self.panes.get(self.active_pane).and_then(Pane::active_tab));
        let focus = tool.or_else(|| tab.map(|t| t.title(cx)));
        crate::main_menu::window_label(focus.as_deref(), &self.shown_workspace_name(cx))
    }

    /// Every open window's row for the Window menu, in their order: a
    /// workspace's by `window_menu_label`, the startup page's as Fleet's
    /// ("Untitled workspace").
    fn window_menu_rows(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (Vec<String>, Vec<AnyWindowHandle>) {
        let this = window.window_handle().window_id();
        let mut labels = Vec::new();
        let mut handles = Vec::new();
        for handle in cx.windows() {
            let label = if handle.window_id() == this {
                Some(self.window_menu_label(window, cx))
            } else if let Some(ws) = handle.downcast::<Workspace>() {
                ws.update(cx, |ws, window, cx| ws.window_menu_label(window, cx))
                    .ok()
            } else if handle.downcast::<crate::start_page::StartPage>().is_some() {
                Some("Untitled workspace".to_string())
            } else {
                None
            };
            if let Some(label) = label {
                labels.push(label);
                handles.push(handle);
            }
        }
        (labels, handles)
    }

    /// `save-file-as` (File › Save As...): the platform's save dialog in the
    /// file's folder; the document is written to the path chosen and its
    /// tabs follow it there. The old file stays as it was saved.
    pub(crate) fn save_file_as(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor().cloned() else {
            return;
        };
        let path = editor.read(cx).path(cx);
        let dir = path
            .as_deref()
            .and_then(Path::parent)
            .map_or_else(|| self.root.clone(), Path::to_path_buf);
        let name = path
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned());
        let chosen = cx.prompt_for_new_path(&dir, name.as_deref());
        cx.spawn(async move |this, cx| {
            let chosen = match chosen.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(e)) => {
                    let _ = this.update(cx, |this, cx| {
                        this.notify_error("Save As failed", format!("{e:#}"), cx)
                    });
                    return;
                }
            };
            let _ = this.update(cx, |this, cx| this.save_editor_as(&editor, chosen, cx));
        })
        .detach();
    }

    fn save_editor_as(&mut self, editor: &Entity<EditorView>, to: PathBuf, cx: &mut Context<Self>) {
        let doc = editor.read(cx).document.clone();
        let from = doc.read(cx).path.clone();
        if from.as_deref() == Some(to.as_path()) {
            self.save_editor(editor, cx);
            return;
        }
        // One document a file: another tab's of the path chosen would not
        // see this one's text.
        let taken = self
            .documents
            .iter()
            .any(|d| d.entity_id() != doc.entity_id() && d.read(cx).path.as_deref() == Some(&to));
        if taken {
            let name = to.display().to_string();
            self.notify_error(
                "Save As failed",
                format!("{name} is open in another tab"),
                cx,
            );
            return;
        }
        if let Some(from) = &from {
            self.smart_document_closed(from);
        }
        doc.update(cx, |d, cx| d.set_path(Some(to.clone()), cx));
        self.save_editor(editor, cx);
        self.smart_document_opened(&doc, cx);
        self.smart_refresh_editors(cx);
        self.touch_recent(&to);
        self.save_layout();
        self.files_changed(cx);
        self.file_tree.update(cx, |tree, _| {
            tree.select_path(&to);
        });
        cx.notify();
    }

    /// `unsplit-all` (View › Layout › Unsplit All): every split's tabs in
    /// one, the active tab staying active.
    pub(crate) fn unsplit_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while self.panes.len() > 1 {
            self.unsplit(&Unsplit, window, cx);
        }
    }

    /// The tree's events beyond opening a file: its menu, and rows moved by drag and drop.
    pub(super) fn on_file_tree_event(&mut self, event: &FileTreeEvent, cx: &mut Context<Self>) {
        match event {
            FileTreeEvent::ContextMenu {
                clicked,
                selected,
                position,
            } => {
                let mut entries = self.file_menu(clicked, selected, cx);
                // Revisit step 13: a table file's import (`workspace/tables.rs`).
                self.add_import_row(&mut entries, cx);
                let focus = self.file_tree.read(cx).focus_handle(cx);
                self.open_menu(entries, *position, Some(focus), cx);
            }
            FileTreeEvent::Moved { from, to } => self.path_renamed(from, to.clone(), cx),
            FileTreeEvent::Renamed { from, to } => {
                self.path_renamed(from, to.clone(), cx);
                let handle = self.file_tree.read(cx).focus_handle(cx);
                self.focus_later(handle, cx);
            }
            FileTreeEvent::Open { .. } => {}
        }
    }

    /// A right click on a tab: the tab becomes active, then its menu opens.
    pub(super) fn tab_context_menu(
        &mut self,
        p: usize,
        ix: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.activate_tab(p, ix, window, cx);
        let focus = self.active_editor().map(|e| e.read(cx).focus_handle(cx));
        let entries = Self::tab_menu(cx);
        self.open_menu(entries, position, focus, cx);
    }

    /// A right click on a split's tab row past its last tab (WEEP's own, at
    /// the owner's ask: VS Code's menu there; Fleet's row has none). The
    /// split becomes the active one, so that its rows act on it.
    pub(super) fn tab_row_context_menu(
        &mut self,
        p: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.panes.get(p).and_then(|pane| pane.active) {
            Some(ix) => self.activate_tab(p, ix, window, cx),
            None if p < self.panes.len() => {
                self.active_pane = p;
                let handle = self.panes[p].focus_handle.clone();
                handle.focus(window, cx);
            }
            None => return,
        }
        let movable = !self.pane_movable_tabs(cx).is_empty();
        let focus = self.active_editor().map(|e| e.read(cx).focus_handle(cx));
        let entries = Self::tab_row_menu(movable, cx);
        self.open_menu(entries, position, focus, cx);
    }

    /// `weep.editor.corner` "ide": the ⋮ at the end of a split's tab row,
    /// as the JetBrains IDEs have one: going to files and places, then the
    /// split's tabs, then splitting (`rust-rover-probe/reports/live-corner.md`;
    /// WEEP's actions and words).
    pub(super) fn tab_row_more_menu(
        &mut self,
        p: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.panes.get(p).and_then(|pane| pane.active) {
            self.activate_tab(p, ix, window, cx);
        }
        let focus = self.active_editor().map(|e| e.read(cx).focus_handle(cx));
        let entries = Self::entries(
            &[
                "Recent Files=goto/recent-file",
                "Recent Locations=weep/recent-locations",
                "Go to File...=goto/file",
                "-",
                "Close All Tabs=tabs/close-all-tabs",
                "Close Other Tabs=tabs/close-other-tabs",
                "Reopen Closed Tab=tabs/reopen-closed-tab",
                "-",
                "split-right",
                "split-down",
            ],
            cx,
        );
        self.open_menu(entries, position, focus, cx);
    }

    /// The tab row's menu: a new file, Goto's file list, a terminal, the
    /// two splits, the split's file tabs in a new window (greyed when none
    /// of its tabs shows a file a window can open).
    fn tab_row_menu(movable: bool, cx: &App) -> Vec<MenuEntry> {
        let mut entries = Self::entries(
            &[
                "New Text File=new-file",
                "Open File...=goto/file",
                "-",
                "terminal/new-tool",
                "-",
                "split-right",
                "split-down",
                "-",
                "weep/move-tab-into-new-window",
                "weep/copy-tab-into-new-window",
            ],
            cx,
        );
        for entry in &mut entries {
            if let MenuEntry::Item(item) = entry {
                if item.action.partial_eq(&MoveTabIntoNewWindow)
                    || item.action.partial_eq(&CopyTabIntoNewWindow)
                {
                    item.enabled = movable;
                }
            }
        }
        entries
    }

    /// A right click in an editor.
    pub(super) fn editor_context_menu(
        &mut self,
        editor: &Entity<EditorView>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let focus = editor.read(cx).focus_handle(cx);
        // A typo under the click (the click put the caret there): its fixes
        // first, as Windows Notepad lists them (the owner's ask; Fleet's
        // menu has no spelling rows), then the menu.
        let mut entries = Vec::new();
        if let Some((range, word, suggestions)) = editor.update(cx, |e, cx| e.typo_at_caret(cx)) {
            for (title, action) in crate::editor::spell::rows(&word, &suggestions) {
                let editor = editor.downgrade();
                let (range, word) = (range.clone(), word.clone());
                entries.push(MenuEntry::custom(title, move |_, cx| {
                    let (range, word, action) = (range.clone(), word.clone(), action.clone());
                    editor
                        .update(cx, |e, cx| {
                            e.apply_spelling_action(range, &word, action, cx)
                        })
                        .ok();
                }));
            }
            entries.push(MenuEntry::Separator);
        }
        // A SQL file with a connection: the name at the caret in the
        // Database tool (the databases revisit's step 9).
        let sql = editor
            .read(cx)
            .path(cx)
            .filter(|p| super::console::is_sql(p));
        if sql.is_some_and(|path| self.console_connection(&path, cx).is_some()) {
            // Its plan (step 18).
            for (label, id) in [
                ("Explain Plan", "weep/database/explain"),
                ("Explain Plan with Run", "weep/database/explain-analyze"),
                ("Select in Database Tool", "weep/database/reveal"),
            ] {
                entries.extend(MenuEntry::labelled(label, id, cx));
            }
            entries.push(MenuEntry::Separator);
        }
        // A Python file: its code to the console (`workspace/repl.rs`).
        entries.extend(self.repl_menu(editor, cx));
        // A Markdown table at the caret: its actions (`workspace/markdown.rs`).
        entries.extend(Self::markdown_table_menu(editor, cx));
        entries.extend(Self::editor_menu(cx));
        self.open_menu(entries, position, Some(focus), cx);
    }

    /// M8: a right click on a breakpoint in an editor's gutter opens Fleet's
    /// breakpoint menu at the pointer (batch 13; `breakpoints::gutter_menu`).
    pub(super) fn breakpoint_context_menu(
        &mut self,
        editor: &Entity<EditorView>,
        position: Point<Pixels>,
        path: &std::path::Path,
        line: usize,
        cx: &mut Context<Self>,
    ) {
        let focus = editor.read(cx).focus_handle(cx);
        let entries = crate::breakpoints::gutter_menu(path, line, cx);
        self.open_menu(entries, position, Some(focus), cx);
    }

    // ---- the Goto panel -------------------------------------------------------------------

    fn goto_sources(&mut self, cx: &mut Context<Self>) -> GotoSources {
        let (show_shortcuts, symbols_first, exclude, search_big_files) = {
            let s = Self::settings(cx);
            (
                s.goto_panel_show_shortcuts(),
                s.ff_preview_file_symbols_in_goto(),
                s.files_exclude(),
                s.ff_search_in_big_unindexed_files(),
            )
        };
        let active = self.active_editor().map(|e| e.read(cx).document.clone());
        let mut docs: Vec<Entity<Document>> = self.documents.clone();
        if let Some(active) = &active {
            docs.retain(|d| d != active);
            docs.insert(0, active.clone());
        }
        let outline = active
            .as_ref()
            .map(|d| d.update(cx, |d, _| d.outline_symbols().to_vec()))
            .unwrap_or_default();
        let symbols = docs
            .iter()
            .filter_map(|d| {
                d.update(cx, |d, _| {
                    let path = d.path.clone()?;
                    let symbols = d.symbols().to_vec();
                    Some((path, symbols))
                })
            })
            .collect();
        let active_tools: Vec<Tool> = self
            .panels
            .iter()
            .flat_map(|p| p.all_tools().map(|t| t.tool))
            .collect();
        // Each open file's caret for its preview: the active tab's, then
        // the first tab's in `find_tab`'s order.
        let mut file_carets = HashMap::new();
        let pane = &self.panes[self.active_pane];
        let active_tab = pane.active.and_then(|ix| pane.tabs.get(ix));
        let tabs = active_tab.into_iter().chain(self.every_tab());
        for editor in tabs.filter_map(Tab::editor) {
            let caret = editor.update(cx, |e, cx| Some((e.path(cx)?, e.cursor_position(cx))));
            if let Some((path, caret)) = caret {
                file_carets.entry(path).or_insert(caret);
            }
        }
        GotoSources {
            root: self.root.clone(),
            files: self.file_index.clone(),
            recent: self.recent.clone(),
            file_carets,
            symbols,
            outline,
            tools: self.offered_tools(),
            tool_titles: self.tool_titles(),
            action_titles: self.tool_action_titles(),
            active_tools,
            workspaces: Layout::recent_workspaces(),
            snippets: self.snippet_sources(cx),
            has_editor: self.active_editor().is_some(),
            runs: self.goto_run_rows(cx),
            repo: self.repo.clone(),
            snapshots: self.goto_snapshots(cx),
            preview_hidden: self.goto_preview_hidden,
            show_shortcuts,
            symbols_first,
            overrides: Self::overrides(cx),
            exclude,
            search_big_files,
            hidden_actions: [self.goto_hidden_actions(), self.hidden_test_actions()].concat(),
            // Filled by `open_goto`, which has the window to ask.
            unavailable_actions: Default::default(),
            // Filled by `open_goto` for the Actions list alone.
            pack_actions: None,
            // Filled by `open_goto` for the Goto list alone.
            pack_groups: Vec::new(),
            // M12: filled by `open_recent_locations` for its list alone.
            locations: Vec::new(),
            changed_only: false,
            here: None,
        }
    }

    /// The actions nothing would take from where the focus is now (asked
    /// before the Goto panel takes it): no listener on the focused
    /// element's path nor a global one, or an editor's action with no
    /// editor. The Actions list greys them (Fleet's does; seen).
    fn unavailable_actions(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> std::collections::HashSet<&'static str> {
        let no_editor = self.active_editor().is_none();
        crate::keymap::ACTION_IDS
            .iter()
            .copied()
            .filter(|id| match action_for(id) {
                None => true,
                Some(action) => {
                    (no_editor && is_editor_action(id))
                        || !(window.is_action_available(&*action, cx)
                            || cx.is_action_available(&*action))
                }
            })
            .collect()
    }

    /// Opens the Goto panel in `mode`. While it is open, the chord of the
    /// list it shows closes it and another list's chord switches to that
    /// list with an empty field (`goto::Reopen`; batch 13). The field
    /// starts with the editor's one-line selection when
    /// `editor.useSelectionForSearch` is on.
    pub(super) fn open_goto(
        &mut self,
        mode: GotoMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(goto) = self.goto.clone() {
            match goto.read(cx).mode().reopen(mode) {
                crate::goto::Reopen::Close => {
                    self.goto = None;
                    self.leave_goto(window, cx);
                    cx.notify();
                }
                crate::goto::Reopen::Switch => {
                    goto.update(cx, |g, cx| g.switch_to(mode, cx));
                    goto.read(cx).focus_handle(cx).focus(window, cx);
                }
            }
            return;
        }
        let use_selection = Self::settings(cx).editor_use_selection_for_search();
        // A snippet takes the selection as `TM_SELECTED_TEXT`, not as a query.
        let initial = if use_selection
            && mode != GotoMode::Workspaces
            && mode != GotoMode::Snippets
            && mode != GotoMode::RecentLocations
        {
            self.active_editor()
                .cloned()
                .map(|e| e.update(cx, |e, cx| e.selected_text(cx)))
                .filter(|t| !t.is_empty() && !t.contains('\n'))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let mut sources = self.goto_sources(cx);
        sources.unavailable_actions = self.unavailable_actions(window, cx);
        sources.pack_actions = self.goto_pack_actions(mode == GotoMode::Actions, cx);
        // The packs' Goto groups, asked once an opening of the Goto list.
        if mode == GotoMode::Everything {
            sources.pack_groups = self.pack_goto_groups(cx);
        }
        let open_document = self.open_document_fn(cx);
        let goto = cx.new(|cx| GotoPanel::new(mode, sources, &initial, open_document, window, cx));
        cx.subscribe_in(&goto, window, Self::on_goto_event).detach();
        self.goto_return = window.focused(cx);
        goto.read(cx).focus_handle(cx).focus(window, cx);
        self.goto = Some(goto);
        self.jump_to = None;
        cx.notify();
    }

    /// Goto closed: the focus goes back where it was opened from (the
    /// keyboard probe, §6), or to the editor.
    fn leave_goto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.goto_return.take() {
            Some(handle) => handle.focus(window, cx),
            None => self.focus_editor_now(window, cx),
        }
    }

    /// How a preview (Goto's, the inline usages') reads a file: an open
    /// document, else the file from disk (never a big one); a fresh document
    /// stays the preview's own and goes with it.
    pub(super) fn open_document_fn(&self, cx: &App) -> crate::goto::OpenDocument {
        let threshold = Self::settings(cx).local_big_file_minimum_threshold_mb();
        let documents = self.documents.clone();
        Rc::new(move |path, cx| {
            if let Some(d) = documents
                .iter()
                .find(|d| d.read(cx).path.as_deref() == Some(path))
            {
                return Some(d.clone());
            }
            let size = std::fs::metadata(path).ok()?.len() as f64 / 1024. / 1024.;
            if size >= threshold {
                return None;
            }
            let text = String::from_utf8(std::fs::read(path).ok()?).ok()?;
            Some(cx.new(|cx| {
                let settings = &cx.global::<AppSettings>().settings;
                Document::new(Some(path.to_path_buf()), &text, settings)
            }))
        })
    }

    /// `find-in-path` / `replace-in-path`: the Text Search tab.
    fn open_text_search(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        // The other of find/replace-in-path on the Text Search tab turns
        // the Replace field on or off, keeping the query.
        if let Some(goto) = self.goto.clone() {
            let g = goto.read(cx);
            if g.mode() == GotoMode::TextSearch && g.replace_mode() != replace {
                goto.update(cx, |g, cx| g.set_replace_mode(replace, cx));
                goto.read(cx).focus_handle(cx).focus(window, cx);
                return;
            }
        }
        self.open_goto(GotoMode::TextSearch, window, cx);
        if replace {
            if let Some(goto) = self.goto.clone() {
                goto.update(cx, |g, cx| g.set_replace_mode(true, cx));
            }
        }
    }

    fn on_goto_event(
        &mut self,
        goto: &Entity<GotoPanel>,
        event: &GotoEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.goto.as_ref() != Some(goto) {
            return;
        }
        match event {
            GotoEvent::Open { target, split } => {
                self.goto = None;
                self.open_goto_target(target.clone(), *split, window, cx);
            }
            GotoEvent::ShowSearch => {
                let seed = goto.read(cx).search_seed(cx);
                self.goto = None;
                self.goto_return = None;
                self.new_search(window, cx)
                    .update(cx, |tool, cx| tool.load(seed, cx));
            }
            GotoEvent::Cancel => {
                self.goto = None;
                self.leave_goto(window, cx);
            }
            GotoEvent::RemoveLocation { path, line } => self.forget_location(path, *line),
            GotoEvent::WantPackActions => {
                let rows = self.goto_pack_actions(true, cx).unwrap_or_default();
                goto.update(cx, |g, cx| g.set_pack_actions(rows, cx));
            }
            GotoEvent::PreviewToggled(hidden) => {
                self.goto_preview_hidden = *hidden;
                self.save_layout();
            }
            GotoEvent::ReplaceAll {
                query,
                replacement,
                files,
            } => self.apply_replace_all(query, replacement, files, cx),
            GotoEvent::ReplaceOne(edit) => {
                match self.apply_replace_one(edit, cx) {
                    Ok(()) => goto.update(cx, |g, _| g.replaced(edit)),
                    Err(reason) => {
                        let name = edit.path.strip_prefix(&self.root).unwrap_or(&edit.path);
                        self.notify(
                            Level::Warning,
                            "Replace",
                            Some(format!("{}: {reason}", name.display())),
                            cx,
                        );
                    }
                }
                self.refresh_searches(cx);
                goto.read(cx).focus_handle(cx).focus(window, cx);
            }
        }
        cx.notify();
    }

    fn goto_editor(
        &mut self,
        path: &Path,
        split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        place: impl FnOnce(&mut EditorView, &mut Context<EditorView>),
    ) {
        let handle = if split {
            // A preview of this file may already be visible. Place the caret
            // in the new view, not the first tab showing the document.
            self.document_for(path, cx).map(|doc| {
                let editor = self.new_editor(doc, cx);
                self.active_pane =
                    self.insert_pane(self.active_pane, crate::tiling::Edge::Right, cx);
                self.insert_tab(TabView::Editor(editor.clone()), false, cx);
                editor.update(cx, place);
                editor.read(cx).focus_handle(cx)
            })
        } else {
            self.open_at(path, false, cx, place)
        };
        match handle {
            Some(handle) => handle.focus(window, cx),
            None => self.focus_editor_now(window, cx),
        }
    }

    pub(super) fn open_goto_target(
        &mut self,
        target: GotoTarget,
        split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            GotoTarget::File(path) => self.goto_editor(&path, split, window, cx, |_, _| {}),
            GotoTarget::Symbol { path, range } => {
                self.goto_editor(&path, split, window, cx, |e, cx| e.select_bytes(range, cx));
            }
            GotoTarget::TextMatch { path, row, range } => {
                self.goto_editor(&path, split, window, cx, |e, cx| {
                    let chars = e.document.read(cx).buffer.search_range(row, range);
                    e.select_range(chars, cx);
                });
            }
            GotoTarget::Action(id) if crate::pack_host::is_pack_action(&id) => {
                // A pack's: on the document Goto was opened over.
                self.leave_goto(window, cx);
                self.run_pack_action(&id, cx);
            }
            GotoTarget::Action(id) => {
                // An editor's action runs in the editor; any other where
                // Goto was opened from (a panel's tool tab keys need the
                // panel's focus), as Fleet's do.
                if is_editor_action(&id) {
                    self.goto_return = None;
                    self.focus_editor_now(window, cx);
                } else {
                    self.leave_goto(window, cx);
                }
                if let Some(action) = action_for(&id) {
                    if is_editor_action(&id) && self.active_editor().is_none() {
                        return;
                    }
                    window.dispatch_action(action, cx);
                }
            }
            GotoTarget::Tool(Tool::Notifications) => {
                self.focus_editor_now(window, cx);
                if !self.notifications_open {
                    self.toggle_notifications(&ToggleNotifications, window, cx);
                }
            }
            GotoTarget::Tool(tool) => self.choose_tool(tool_side(tool), tool, window, cx),
            GotoTarget::Workspace(root) => {
                self.focus_editor_now(window, cx);
                crate::open_workspace_window(root, Vec::new(), false, (1280., 800.), cx);
            }
            GotoTarget::Snippet(snippet) => self.insert_chosen_snippet(&snippet, window, cx),
            // M12 (`workspace/goto_kinds.rs`).
            GotoTarget::Run { name, debug, .. } => {
                self.focus_editor_now(window, cx);
                self.goto_run(&name, debug, cx);
            }
            GotoTarget::Branch(name) => self.goto_branch(name, window, cx),
            GotoTarget::Commit { id, index } => self.goto_commit(id, index, window, cx),
            GotoTarget::Snapshot(id) => self.goto_snapshot(id, window, cx),
            // A pack's Goto item: its action, else its place.
            GotoTarget::Pack {
                action,
                key,
                location,
            } => {
                if let Some(action) = action {
                    self.leave_goto(window, cx);
                    self.run_pack_action_with(&action, Some(key), cx);
                } else if let Some(at) = location {
                    if split {
                        self.split_right(&SplitRight, window, cx);
                    }
                    self.open_pack_location(at, cx);
                    self.focus_editor_now(window, cx);
                }
            }
        }
    }

    // ---- actions ------------------------------------------------------------------------

    pub(super) fn goto_everything(
        &mut self,
        _: &GotoEverything,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_goto(GotoMode::Everything, window, cx);
    }
    pub(super) fn goto_file(&mut self, _: &GotoFile, window: &mut Window, cx: &mut Context<Self>) {
        self.open_goto(GotoMode::Files, window, cx);
    }
    pub(super) fn goto_symbol(
        &mut self,
        _: &GotoSymbol,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_goto(GotoMode::Symbols, window, cx);
    }
    pub(super) fn goto_action(
        &mut self,
        _: &GotoAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_goto(GotoMode::Actions, window, cx);
    }
    pub(super) fn goto_tool(&mut self, _: &GotoTool, window: &mut Window, cx: &mut Context<Self>) {
        self.open_goto(GotoMode::Tools, window, cx);
    }
    pub(super) fn goto_recent_file(
        &mut self,
        _: &GotoRecentFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_goto(GotoMode::Files, window, cx);
    }
    /// `show-file-symbols`: the Symbols in File list for the active file.
    pub(super) fn show_file_symbols(
        &mut self,
        _: &ShowFileSymbols,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_editor().is_none() {
            return;
        }
        self.open_goto(GotoMode::SymbolsInFile, window, cx);
    }
    pub(super) fn toggle_goto_preview(
        &mut self,
        _: &ToggleGotoPreview,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.goto.clone() {
            Some(goto) => goto.update(cx, |g, cx| g.toggle_preview(cx)),
            None => {
                self.goto_preview_hidden = !self.goto_preview_hidden;
                self.save_layout();
            }
        }
    }
    /// `open` (Ctrl+O): the path prompt, on the workspace's folder.
    pub(super) fn open_path_prompt(
        &mut self,
        _: &OpenPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let base = self.root.clone();
        let initial = crate::open_path::initial_text(&base);
        self.open_prompt(
            PromptKind::OpenPath { base },
            &initial,
            Vec::new(),
            window,
            cx,
        );
    }

    /// The path entered: a folder opens as a workspace in a new window (this
    /// one stays, as Fleet's), a file as a tab here; None when nothing is
    /// there (the prompt stays open and says so).
    pub(super) fn open_entered_path(
        &mut self,
        base: &Path,
        text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let home = crate::open_path::home();
        match crate::open_path::target(text, base, home.as_deref()) {
            crate::open_path::Target::Folder(root) => {
                // The size `show-recent-workspaces` opens one at.
                cx.defer(move |cx| {
                    crate::open_workspace_window(root, Vec::new(), false, (1280., 800.), cx)
                });
                true
            }
            crate::open_path::Target::File(path) => {
                self.open_path(path, false, cx);
                true
            }
            crate::open_path::Target::Missing => false,
        }
    }

    pub(super) fn show_recent_workspaces(
        &mut self,
        _: &ShowRecentWorkspaces,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_goto(GotoMode::Workspaces, window, cx);
    }
    pub(super) fn find_in_path(
        &mut self,
        _: &FindInPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // From the Files tool on one folder (its menu's "Find in Files..."
        // row): Fleet opens Text Search with that folder in "In folder".
        let folder = match self.target_files(window, cx).as_slice() {
            [one] if one.is_dir() => Some(one.clone()),
            _ => None,
        };
        self.open_text_search(false, window, cx);
        if let (Some(folder), Some(goto)) = (folder, self.goto.clone()) {
            goto.update(cx, |g, cx| g.set_folder(&folder, cx));
        }
    }
    pub(super) fn replace_in_path(
        &mut self,
        _: &ReplaceInPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_text_search(true, window, cx);
    }
    /// `search/jump-to-tool`: the Search tool in its panel with the field focused.
    pub(super) fn search_jump_to_tool(
        &mut self,
        _: &SearchJumpToTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_tool(Side::Left, Tool::Search, window, cx);
        self.searches[&0].update(cx, |tool, cx| tool.select_query(cx));
    }

    pub(super) fn search_new_tool(
        &mut self,
        _: &SearchNewTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.new_search(window, cx);
    }

    fn new_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<SearchTool> {
        let view = Self::make_search_tool(self.root.clone(), window, cx);
        let instance = view.entity_id().as_u64() as usize;
        self.searches.insert(instance, view.clone());
        self.wire_search(instance, window, cx);
        let side = self.side_showing(Tool::Search).unwrap_or(Side::Left);
        let panel = self.panel_mut(side);
        panel.seek(|t| t.matches_jump(Tool::Search));
        let ix = panel
            .tools
            .iter()
            .rposition(|t| t.tool == Tool::Search)
            .map_or(panel.tools.len(), |i| i + 1);
        panel.tools.insert(
            ix,
            ToolTab {
                tool: Tool::Search,
                instance,
            },
        );
        panel.active = ix;
        panel.open = true;
        self.chooser = None;
        self.focus_tool_tab(side, ix, window, cx);
        self.save_layout();
        cx.notify();
        view
    }

    pub(super) fn files_jump_to_tool(
        &mut self,
        _: &FilesJumpToTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_tool(Side::Left, Tool::Files, window, cx);
    }

    pub(super) fn new_folder(
        &mut self,
        _: &NewFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dir = self.target_dir(window, cx);
        self.open_prompt(PromptKind::NewFolder { dir }, "", Vec::new(), window, cx);
    }
    pub(super) fn toggle_hidden_files(
        &mut self,
        _: &ToggleHiddenFiles,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.file_tree.update(cx, |tree, cx| tree.toggle_hidden(cx));
    }
    pub(super) fn open_in_associated_application(
        &mut self,
        _: &OpenInAssociatedApplication,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for path in self.target_files(window, cx) {
            cx.open_with_system(&path);
        }
    }
    pub(super) fn show_in_file_manager(
        &mut self,
        _: &ShowInFileManager,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = self.target_files(window, cx).first() {
            cx.reveal_path(path);
        }
    }
    pub(super) fn copy_path(&mut self, _: &CopyPath, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.target_files(window, cx);
        if paths.is_empty() {
            return;
        }
        let text = paths
            .iter()
            .map(|p| display_path(p))
            .collect::<Vec<_>>()
            .join("\n");
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
    pub(super) fn copy_relative_path(
        &mut self,
        _: &CopyRelativePath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.root.clone();
        let paths = self.target_files(window, cx);
        if paths.is_empty() {
            return;
        }
        let text = paths
            .iter()
            .map(|p| display_path(p.strip_prefix(&root).unwrap_or(p)))
            .collect::<Vec<_>>()
            .join("\n");
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
    /// `tabs/close-all-tabs`: every tab of the active split.
    pub(super) fn close_all_tabs(
        &mut self,
        _: &CloseAllTabs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = self.active_pane;
        let tabs = self.tab_ids(p, |_, _| true);
        self.close_tabs(tabs, window, cx);
    }
    pub(super) fn about(&mut self, _: &About, _: &mut Window, cx: &mut Context<Self>) {
        self.notify(
            Level::Info,
            format!("WEEP {}", env!("CARGO_PKG_VERSION")),
            Some("A native code editor in the shape of JetBrains Fleet.".into()),
            cx,
        );
    }

    /// `show-context-menu` from the keyboard: the focused view's menu by its
    /// row, caret or tab.
    pub(super) fn show_context_menu(
        &mut self,
        _: &ShowContextMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let position = window.mouse_position();
        // The Run & Debug popup: its selected row's "…" menu.
        if let Some(popup) = self.run_popup.clone() {
            if popup.read(cx).focus_handle(cx).contains_focused(window, cx) {
                popup.update(cx, |p, cx| p.more_selected(window, cx));
                return;
            }
        }
        let tree = self.file_tree.clone();
        if tree.read(cx).focus_handle(cx).contains_focused(window, cx) {
            tree.update(cx, |tree, cx| tree.request_context_menu(position, cx));
            return;
        }
        // The focused view's own menu, not the editor's under another view
        // (the sweep saw the editor's open over the Git tool). A list's
        // own menu went first (`list::ContextMenu`); here are the editor's,
        // a tab's, a panel tab's.
        if let Some(editor) = self.active_editor().cloned() {
            if editor
                .read(cx)
                .focus_handle(cx)
                .contains_focused(window, cx)
            {
                // Under the caret, not at the pointer (the keyboard probe:
                // by the row, nothing highlighted).
                let position = editor.update(cx, |e, cx| {
                    let caret = e.caret(cx);
                    e.eval_char_window_bounds(caret, window, cx).bottom_left()
                });
                self.editor_context_menu(&editor, position, cx);
                return;
            }
        }
        // A tool in a panel with no menu of its own: its tab's.
        if self.panel_tab_menu_by_key(window, cx) {
            return;
        }
        // A tab that is no editor (Settings, Changed Files, a preview):
        // the tab's menu, under the tab.
        let Some(p) = self
            .panes
            .iter()
            .position(|pane| pane.focus_handle.contains_focused(window, cx))
        else {
            return;
        };
        let Some(ix) = self.panes[p].active else {
            return;
        };
        let at = self.panes[p]
            .slots
            .borrow()
            .iter()
            .find(|(i, _)| *i == Some(ix))
            .map(|(_, b)| b.bottom_left())
            .unwrap_or(position);
        self.tab_context_menu(p, ix, at, window, cx);
    }
    /// The main menu, under the toolbar's menu button (batch 7: its left edge
    /// on the button's, 2 px below the toolbar; on Linux at its bottom), its
    /// rows greyed by what has the focus and what there is.
    pub(super) fn show_main_menu(
        &mut self,
        _: &ShowMainMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let m = *cx.global::<Metrics>();
        let position = if crate::skin::Skin::current(cx) == crate::skin::Skin::Tui {
            // Under the bar, from the first column the bar's marks use.
            let cell = crate::skin::Cell::current(cx);
            let lead = if cfg!(target_os = "macos") && !window.is_fullscreen() {
                (crate::theme::metrics::TRAFFIC_LIGHTS_WIDTH / cell.w).ceil() as usize
            } else {
                1
            };
            point(cell.cols(lead), crate::toolbar::tui_height(window, cx))
        } else {
            // On Linux Fleet's menu hangs from the toolbar's bottom edge
            // (the menu look probe, 2026-12-18), elsewhere 2 px below it.
            let below = if cfg!(target_os = "linux") {
                0.
            } else {
                m.popup_offset_y
            };
            point(
                px(m.toolbar_pad_x + m.toolbar_button + m.toolbar_gap),
                px(m.toolbar_height + below),
            )
        };
        let focus = window.focused(cx);
        let mut state = self.main_menu_state(Some(window), cx);
        state.recents = self.main_menu_recents();
        let (labels, handles) = self.window_menu_rows(window, cx);
        state.windows = labels;
        let entries = self.main_menu(&state, &handles, cx);
        let menu = cx.new(|cx| ContextMenu::new(entries, position, focus, cx).with_chord_room());
        self.show_menu(menu, cx);
        self.menu_button = Some(crate::toolbar::Button::MainMenu);
    }
    /// `open-settings`: the Settings tool as a tab in the active split (one
    /// per workspace; an open one is activated).
    pub(super) fn open_settings(
        &mut self,
        _: &OpenSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Each pack's settings page shows: its pack is started for it
        // (`workspace/packs.rs`).
        self.load_pack_pages(cx);
        // The Settings tab dropped on a panel is shown there: there is one.
        let docked = self
            .docked
            .iter()
            .find_map(|(_, tab)| matches!(tab.view, TabView::Settings(_)).then(|| tab.id()));
        if let Some(id) = docked {
            if self.reveal_docked(id, cx) {
                return;
            }
        }
        for p in 0..self.panes.len() {
            if let Some(ix) = self.panes[p]
                .tabs
                .iter()
                .position(|t| matches!(t.view, TabView::Settings(_)))
            {
                self.activate_tab(p, ix, window, cx);
                return;
            }
        }
        let root_name = self.file_tree.read(cx).root_name();
        // M10: the workspace scope's toolchain rows come from this
        // workspace, asked at each frame; its links open its file.
        let rows: crate::settings_view::ToolchainRows = {
            let this = cx.weak_entity();
            std::rc::Rc::new(move |cx: &App| {
                this.upgrade()
                    .map(|w| w.read(cx).toolchain_rows(cx))
                    .unwrap_or_default()
            })
        };
        let root = self.root.clone();
        // The web pack's step 2: the "On reformat" rows, where a tool may run.
        let formatting: crate::settings_view::FormattingPresent = {
            let this = cx.weak_entity();
            std::rc::Rc::new(move |cx: &App| {
                this.upgrade()
                    .map(|w| w.read(cx).formatting_present())
                    .unwrap_or_default()
            })
        };
        // The registry lookups' rows, where their build tool is.
        let lookups: crate::settings_view::LookupsPresent = {
            let this = cx.weak_entity();
            std::rc::Rc::new(move |cx: &App| {
                this.upgrade()
                    .map(|w| w.read(cx).present.lookups_keys())
                    .unwrap_or_default()
            })
        };
        let view = cx.new(|cx| {
            SettingsView::new(root_name, root, Some(rows), cx)
                .with_formatting(formatting)
                .with_lookups(lookups)
        });
        cx.subscribe(
            &view,
            |this, _, event: &crate::settings_view::SettingsViewEvent, cx| {
                let crate::settings_view::SettingsViewEvent::EditWorkspaceFile(key) = event;
                this.edit_workspace_settings(*key, cx);
            },
        )
        .detach();
        let p = self.active_pane;
        let pane = &mut self.panes[p];
        pane.tabs.push(Tab {
            view: TabView::Settings(view),
            preview: false,
        });
        pane.active = Some(pane.tabs.len() - 1);
        pane.scroll.scroll_to_item(pane.tabs.len() - 1);
        self.focus_editor_now(window, cx);
        self.after_activate(cx);
    }
    /// `notifications/toggle`: Fleet's Notifications popup under the toolbar's
    /// bell (batch 7); what it shows reads once it has been open
    /// `NOTIFICATION_READ_MS` (M10 forms: the cards' fill, their dots and the
    /// bell's badge go then, not on opening).
    ///
    /// M10: as Fleet's (`fixes/f10-bell.png` to `f16.png`), the open popup
    /// holds the focus: Escape closes it and the focus goes back where it
    /// was; a click anywhere else, the bell included, only closes it. WEEP
    /// also closes it when another popup takes the focus (Fleet ignores
    /// Goto's chord while it is open).
    pub(super) fn toggle_notifications(
        &mut self,
        _: &ToggleNotifications,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.notifications_open {
            self.close_notifications(window, cx);
            return;
        }
        self.notifications_open = true;
        {
            self.notifications_return = window.focused(cx);
            self.notifications_focus.focus(window, cx);
            // Its buttons are stops for Tab from the start (`focus_cycle.rs`),
            // and the toasts go: the cards show them, with their buttons.
            let home = self.notifications_focus.clone();
            let tui = crate::skin::Skin::current(cx) == crate::skin::Skin::Tui;
            self.notifications.update(cx, |n, cx| {
                n.home = Some(home);
                n.dismiss_toasts(cx);
                n.popup_stops(tui, cx);
            });
            self.notifications_opened += 1;
            let opened = self.notifications_opened;
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(
                        crate::theme::metrics::NOTIFICATION_READ_MS,
                    ))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this.notifications_open && this.notifications_opened == opened {
                        this.notifications.update(cx, |n, cx| n.mark_all_read(cx));
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// Closes the Notifications popup, the focus going back to what had it
    /// when it opened (or the editor) unless it has already moved on.
    pub(super) fn close_notifications(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.notifications_open {
            return;
        }
        self.notifications_open = false;
        let back = self.notifications_return.take();
        if self.notifications_focus.is_focused(window) {
            match back {
                Some(handle) => handle.focus(window, cx),
                None => self.focus_editor_now(window, cx),
            }
        }
        cx.notify();
    }

    /// The focus left the open popup for something else (another popup, a
    /// click that focused a view): it closes.
    pub(super) fn notifications_blurred(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.notifications_open && !self.notifications_focus.contains_focused(window, cx) {
            self.notifications_return = None;
            self.close_notifications(window, cx);
        }
    }

    /// The Notifications popup: a 32 px header (title, two icon buttons), a
    /// separator, then the rows or the empty state.
    fn render_notifications_popup(
        &self,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        if crate::skin::Skin::current(cx) == crate::skin::Skin::Tui {
            return self.render_notifications_popup_tui(theme, m);
        }
        let empty = self.notifications.read(cx).is_empty();
        // A header button as a stop with Fleet's ring while it has the focus.
        let header_stop = |el: gpui::Stateful<gpui::Div>,
                           ix: usize,
                           press: crate::notifications::LinkFn|
         -> AnyElement {
            match self.notifications.read(cx).header_stop(ix, window) {
                Some((handle, focused)) => crate::focus_cycle::ring(
                    crate::focus_cycle::stop(el, &handle, move |w, cx| press(w, cx)),
                    focused,
                    m.button_radius,
                    theme,
                    m,
                )
                .into_any_element(),
                None => el.into_any_element(),
            }
        };
        let icon_button =
            |id: &'static str, path: &'static str, action: fn() -> Box<dyn Action>, ix: usize| {
                let el = div()
                    .id(id)
                    .size(px(m.goto_icon_button))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(m.button_radius))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.ghost_hovered))
                    .on_click(move |_, window, cx| window.dispatch_action(action(), cx))
                    .child(icon(path, m.icon_size, theme.icon_primary));
                header_stop(
                    el,
                    ix,
                    Rc::new(move |window, cx| window.dispatch_action(action(), cx)),
                )
            };
        let header = div()
            .h(px(m.notifications_header - 1.))
            .flex_shrink_0()
            .pl(px(m.notifications_pad_x))
            .pr(px(m.notifications_icon_gap))
            .flex()
            .items_center()
            .gap(px(m.notifications_icon_gap))
            // Regular weight, as Fleet's (M10 pass).
            .child(div().flex_1().child("Notifications"))
            // M10 forms: the crossed bell mutes and unmutes.
            .child({
                let notifications = self.notifications.clone();
                let root = self.root.clone();
                let muted = self.notifications.read(cx).muted();
                let toggle: crate::notifications::LinkFn = Rc::new(move |_, cx| {
                    notifications.update(cx, |n, cx| n.toggle_muted(cx));
                    // M10: kept across a restart.
                    let muted = notifications.read(cx).muted();
                    crate::layout::Layout::save_notifications_muted(&root, muted);
                });
                let click = toggle.clone();
                let el = div()
                    .id("notifications-mute")
                    .size(px(m.goto_icon_button))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(m.button_radius))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.ghost_hovered))
                    .tooltip(crate::tooltip::Tooltip::text(if muted {
                        "Unmute All Notifications"
                    } else {
                        "Mute All Notifications"
                    }))
                    .on_click(move |_, window, cx| click(window, cx))
                    .child(icon(
                        "weep/notifications-off",
                        m.icon_size,
                        theme.icon_primary,
                    ));
                header_stop(el, crate::notifications::MUTE, toggle)
            })
            .child(icon_button(
                "notifications-settings",
                "weep/sliders-outline",
                || Box::new(OpenSettings),
                crate::notifications::SETTINGS,
            ))
            .child(icon_button(
                "notifications-clear",
                "expui/general/delete",
                || Box::new(ClearNotifications),
                crate::notifications::CLEAR,
            ));
        let body: AnyElement = if empty {
            div()
                .h(px(m.notifications_empty_height))
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.text_secondary)
                .child("You don't have any unread notifications")
                .into_any_element()
        } else {
            div()
                .max_h(px(m.goto_max_height / 2.))
                .min_h_0()
                .flex()
                .flex_col()
                .child(self.notifications.clone())
                .into_any_element()
        };
        notifications_backdrop(
            &self.notifications_focus,
            &self.notifications,
            false,
            div()
                .id("notifications-popup")
                .occlude()
                .absolute()
                .right(px(m.notifications_right))
                .top(px(m.toolbar_height + m.notifications_top_gap))
                .w(px(m.notifications_width))
                .flex()
                .flex_col()
                .rounded(px(m.popup_radius))
                .border_1()
                .border_color(theme.popup_border)
                .bg(theme.popup_bg)
                .map(|d| theme.ui_text(d))
                .text_color(theme.popup_text)
                .shadow(vec![BoxShadow {
                    color: theme.shadow_medium,
                    offset: point(px(0.), px(m.popup_shadow_offset_y)),
                    blur_radius: px(m.popup_shadow_blur),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .child(header)
                .child(div().h(px(1.)).flex_shrink_0().bg(theme.popup_separator))
                .child(body),
        )
    }
    /// The Notifications popup in the tui skin: a box under the toolbar's
    /// mark, its right frame a cell in from the window's right edge.
    fn render_notifications_popup_tui(&self, theme: &Theme, m: &Metrics) -> AnyElement {
        let notifications = self.notifications.clone();
        let focus = self.notifications_focus.clone();
        let theme = theme.clone();
        let m = *m;
        crate::skin::with_window(move |window, cx| {
            let cell = crate::skin::Cell::current(cx);
            let viewport = window.viewport_size();
            let win_cols = crate::skin::Cell::fit(viewport.width, cell.w);
            let win_rows = crate::skin::Cell::fit(viewport.height, cell.h);
            let top = crate::toolbar::tui_height(window, cx);
            let top_rows = crate::skin::Cell::fit(top, cell.h) + 1;
            let cols = ((m.notifications_width / cell.w).round() as usize)
                .max(30)
                .min(win_cols.saturating_sub(2));
            let max_rows = win_rows.saturating_sub(top_rows + 2).max(5);
            let popup = notifications.read(cx).render_popup_tui(
                cell,
                cols,
                max_rows,
                &notifications,
                &theme,
                &m,
                window,
            );
            notifications_backdrop(
                &focus,
                &notifications,
                true,
                popup
                    .id("notifications-popup")
                    .occlude()
                    .absolute()
                    .left(cell.cols(win_cols.saturating_sub(cols + 2)))
                    .top(cell.rows(top_rows))
                    .text_color(theme.popup_text),
            )
        })
        .into_any_element()
    }

    pub(super) fn clear_notifications(
        &mut self,
        _: &ClearNotifications,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.notifications.update(cx, |n, cx| n.clear(cx));
    }

    // ---- the Search tool's events ------------------------------------------------------

    fn on_search_tool_event(
        &mut self,
        tab: ToolTab,
        event: &SearchToolEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SearchToolEvent::OpenMatch {
                path,
                row,
                range,
                split: _,
                preview: true,
            } => {
                let select = |e: &mut EditorView, cx: &mut Context<EditorView>| {
                    let chars = e.document.read(cx).buffer.search_range(*row, range.clone());
                    e.select_range(chars, cx);
                };
                let docked = self
                    .docked
                    .iter()
                    .find(|(_, tab)| tab.path(cx).as_deref() == Some(path.as_path()))
                    .and_then(|(_, tab)| tab.editor().cloned());
                if let Some(editor) = docked {
                    if self.show_docked(editor.entity_id(), Some(tab), cx) {
                        editor.update(cx, select);
                    }
                    return;
                }
                let pane = self.find_tab(path, cx).map_or(self.active_pane, |(p, _)| p);
                if self.can_show_from(Some(tab), self.panes[pane].id) {
                    self.open_at(path, Self::settings(cx).editor_preview_tab(), cx, select);
                }
            }
            SearchToolEvent::OpenMatch {
                path,
                row,
                range,
                split,
                preview: false,
            } => {
                self.open_goto_target(
                    GotoTarget::TextMatch {
                        path: path.clone(),
                        row: *row,
                        range: range.clone(),
                    },
                    *split,
                    window,
                    cx,
                );
            }
            SearchToolEvent::ReplaceAll {
                query,
                replacement,
                files,
            } => self.apply_replace_all(query, replacement, files, cx),
        }
    }

    fn replacement_text(doc: &Document) -> anyhow::Result<String> {
        anyhow::ensure!(
            !doc.is_read_only() && doc.too_big().is_none(),
            "File is read-only"
        );
        anyhow::ensure!(
            !doc.conflict && !doc.disk_changed() && !doc.is_gone(),
            "File changed on disk"
        );
        Ok(doc.buffer.text())
    }

    fn apply_replace_one(
        &mut self,
        edit: &Replacement,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        self.open_path(edit.path.clone(), false, cx);
        let Some(editor) = self.editor_for_path(&edit.path, cx) else {
            anyhow::bail!("Cannot open the file for editing");
        };
        let text = Self::replacement_text(editor.read(cx).document.read(cx))?;
        let Some(range) = edit.range_in(&text) else {
            anyhow::bail!("Search results have changed");
        };
        if !edit.changes_text() {
            return Ok(());
        }
        let before = editor.read(cx).version(cx);
        editor.update(cx, |e, cx| e.replace_range(range, &edit.with, cx));
        anyhow::ensure!(
            editor.read(cx).version(cx) != before,
            "Could not edit this document"
        );
        Ok(())
    }

    /// `replace-in-path`: open documents are edited (one undo step each),
    /// the rest rewritten on disk.
    fn apply_replace_all(
        &mut self,
        query: &GrepQuery,
        replacement: &str,
        files: &[FileMatches],
        cx: &mut Context<Self>,
    ) {
        let mut files_changed = 0;
        let mut count = 0;
        let mut skipped = 0;
        let mut first_error = String::new();
        for file in files {
            match self.replace_in_file(file, query, replacement, cx) {
                Ok(0) => {}
                Ok(n) => {
                    count += n;
                    files_changed += 1;
                }
                Err(reason) => {
                    if skipped == 0 {
                        let name = file.path.strip_prefix(&self.root).unwrap_or(&file.path);
                        first_error = format!("{}: {reason}", name.display());
                    }
                    skipped += 1;
                }
            }
        }
        self.files_changed(cx);
        let mut message = format!(
            "Replaced {count} occurrence{} in {files_changed} file{}",
            if count == 1 { "" } else { "s" },
            if files_changed == 1 { "" } else { "s" }
        );
        let level = if skipped > 0 {
            let noun = if skipped == 1 { "file" } else { "files" };
            message.push_str(&format!(". Skipped {skipped} {noun}. {first_error}"));
            Level::Warning
        } else {
            Level::Info
        };
        self.notify(level, "Replace in Files", Some(message), cx);
    }

    fn replace_in_file(
        &mut self,
        file: &FileMatches,
        query: &GrepQuery,
        replacement: &str,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<usize> {
        let path = &file.path;
        let editor = self.editor_for_path(path, cx);
        let document = editor
            .as_ref()
            .map(|e| e.read(cx).document.clone())
            .or_else(|| self.open_document_for(path, cx));
        let text = if let Some(doc) = &document {
            Self::replacement_text(doc.read(cx))?
        } else {
            let meta = std::fs::symlink_metadata(path)?;
            anyhow::ensure!(
                meta.is_file() && !meta.permissions().readonly(),
                "Not a writable file"
            );
            std::fs::read_to_string(path)?
        };
        let Some(changes) = query.checked_edits(file, &text, replacement) else {
            anyhow::bail!("Search results have changed");
        };
        let count = changes.count();
        if count == 0 {
            return Ok(0);
        }
        if let Some(editor) = editor {
            let edits = changes.into_char_ranges();
            let before = editor.read(cx).version(cx);
            editor.update(cx, |e, cx| e.replace_ranges(edits, cx));
            anyhow::ensure!(
                editor.read(cx).version(cx) != before,
                "Could not edit this document"
            );
        } else {
            let changed = changes.into_text();
            if let Some(doc) = document {
                doc.update(cx, |d, cx| d.edit(cx, |buffer| buffer.set_text(&changed)));
            } else {
                std::fs::write(path, changed)?;
            }
        }
        Ok(count)
    }

    // ---- rendering -----------------------------------------------------------------------

    /// The popups over the window: the Goto panel, a menu, a dialog, the toasts.
    pub(super) fn render_workbench_overlays(
        &self,
        theme: &Theme,
        m: &Metrics,
        self_entity: Entity<Workspace>,
        window: &Window,
        cx: &App,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if let Some(goto) = &self.goto {
            out.push(goto.clone().into_any_element());
        }
        if let Some(popup) = &self.run_popup {
            out.push(popup.clone().into_any_element());
        }
        out.extend(self.smart_overlays(theme, m, self_entity.clone(), window));
        out.extend(self.toolchain_overlays()); // M10: the toolchain list
        out.extend(self.selector_overlay());
        out.extend(self.shortcut_dialog_overlay()); // the Keymap tab's shortcut dialog
        out.extend(self.console_overlays()); // a SQL file's connection list
        if let Some(menu) = &self.menu {
            out.push(menu.clone().into_any_element());
        }
        if let Some(dialog) = &self.dialog {
            out.push(dialog.clone().into_any_element());
        }
        // Step 14: the calls an agent waits on the user's answer for.
        out.extend(self.mcp_overlay(theme, m, self_entity.clone(), cx));
        let notifications = self.notifications.clone();
        if let Some(toasts) =
            self.notifications
                .read(cx)
                .render_toasts(theme, m, &notifications, cx)
        {
            out.push(toasts.into_any_element());
        }
        if self.notifications_open {
            out.push(self.render_notifications_popup(theme, m, window, cx));
        }
        out.extend(self.render_shortcut_overlay(theme, m));
        out.extend(debug_tooltips());
        out
    }

    /// `Notifications` is the tool's own view; the panel shows it directly.
    pub(super) fn notifications_view(&self) -> Entity<Notifications> {
        self.notifications.clone()
    }
}

/// M10: the open Notifications popup over a window-wide backdrop that takes
/// any click outside it and only closes the popup (Fleet's: a click on the
/// bell or on the toolbar's search icon closed it and did nothing else,
/// `fixes/f12-bell-twice.png`, `f16.png`); the popup holds `focus`, where
/// Escape closes it. Tab and Shift+Tab walk its buttons and its cards'
/// links and crosses (`focus_cycle.rs`), Enter and Space press them.
fn notifications_backdrop(
    focus: &FocusHandle,
    notifications: &Entity<Notifications>,
    tui: bool,
    popup: impl IntoElement,
) -> AnyElement {
    let (next, prev) = (notifications.clone(), notifications.clone());
    let step =
        move |n: &Entity<Notifications>, forward: bool, window: &mut Window, cx: &mut App| {
            let stops = n.update(cx, |n, cx| n.popup_stops(tui, cx));
            crate::focus_cycle::step(&stops, forward, window, cx);
        };
    deferred(
        div()
            .id("notifications-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .track_focus(focus)
            .key_context("Popup")
            .on_action(move |_: &crate::actions::PopupTab, window, cx| {
                step(&next, true, window, cx)
            })
            .on_action(move |_: &crate::actions::PopupBackTab, window, cx| {
                step(&prev, false, window, cx)
            })
            .on_action(|_: &crate::actions::PopupCancel, window, cx| {
                window.dispatch_action(Box::new(ToggleNotifications), cx)
            })
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.dispatch_action(Box::new(ToggleNotifications), cx)
            })
            .on_mouse_down(MouseButton::Right, |_, window, cx| {
                cx.stop_propagation();
                window.dispatch_action(Box::new(ToggleNotifications), cx)
            })
            .child(popup),
    )
    .into_any_element()
}

/// Debug builds: `WEEP_DEBUG_TOOLTIPS=1` pins a one-line and a two-line
/// tooltip over the window, for screenshots of a state only a hover reaches.
#[cfg(debug_assertions)]
fn debug_tooltips() -> Option<AnyElement> {
    std::env::var_os("WEEP_DEBUG_TOOLTIPS")?;
    Some(
        crate::skin::with_window(|window, cx| {
            let one = crate::tooltip::Tooltip::with_shortcut("Open Problems", "⌘E")(window, cx);
            let two = crate::tooltip::Tooltip::with_detail("Toggle Left Panel", "⌘B")(window, cx);
            deferred(
                div()
                    .absolute()
                    .left(px(300.))
                    .top(px(300.))
                    .flex()
                    .gap(px(80.))
                    .child(one)
                    .child(two),
            )
            .with_priority(200)
            .into_any_element()
        })
        .into_any_element(),
    )
}

#[cfg(not(debug_assertions))]
fn debug_tooltips() -> Option<AnyElement> {
    None
}

/// What git said, without the command line `weep-git` puts before it and
/// without git's "error:" or "fatal:" (a notification reads as a sentence).
fn git_sentence(error: &str) -> String {
    let text = error
        .rsplit("fatal: ")
        .next()
        .unwrap_or(error)
        .rsplit("error: ")
        .next()
        .unwrap_or(error)
        .trim();
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => error.to_string(),
    }
}
