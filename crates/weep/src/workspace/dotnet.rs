//! The C# and F# pack's rung 5 (`docs/csharp.md`, "Rung 5: build"): what
//! of the .NET build tool is not the common build tool's tool's.
//!
//! - The active solution, a workspace's setting `weep.dotnet.solution`
//!   (a path against its root): Fleet's `dotnet/open-solution` lists the
//!   workspace's solutions to choose one, `dotnet/set-solution` takes the
//!   solution selected in Files (or the active tab's), and
//!   `dotnet/close-active-solution` takes the choice away. The build
//!   tool's tool notes the active one, and a server that is told its
//!   projects (`smart/projects.rs`) opens it.
//! - Fleet's `dotnet/solution/build-solution`, `rebuild-solution` and
//!   `clean-up-solution` on the active solution (the only one where none
//!   is chosen), `build-project` on the project of the file at hand; each
//!   a `weep.dotnet-build` row run in a run tab, MSBuild's lines the
//!   Problems tool's.
//! - Restore, the one start here that fetches, only ever on a click:
//!   `weep/dotnet/restore`, and the "Restore" link on a not-restored
//!   notice (a run's, a server's).
//! - Fleet's `dotnet.build.restoreBeforeBuild` and
//!   `dotnet.build.parallelProcessCount` laid on a build row's command,
//!   the first from the user's own settings alone.
//!
//! Which solution an action means, and which solutions there are, are
//! `weep_dotnet::project`'s tested plain functions.

use super::*;
use crate::list_popup::{ListPopup, ListPopupEvent, ListRow};
use weep_dotnet::project::{active_solution, solutions_among, NoSolution, SOLUTION_KEY};

pub(super) fn actions(d: Div, cx: &Context<Workspace>) -> Div {
    d.on_action(cx.listener(Workspace::dotnet_open_solution))
        .on_action(cx.listener(Workspace::dotnet_set_solution))
        .on_action(cx.listener(Workspace::dotnet_close_solution))
        .on_action(cx.listener(Workspace::dotnet_build_solution))
        .on_action(cx.listener(Workspace::dotnet_rebuild_solution))
        .on_action(cx.listener(Workspace::dotnet_clean_solution))
        .on_action(cx.listener(Workspace::dotnet_build_project))
        .on_action(cx.listener(Workspace::dotnet_restore))
}

/// What the actions say where there is nothing to act on (WEEP's own
/// words, estimates).
const NO_SOLUTION: &str = "No solution in this workspace";
const CHOOSE_SOLUTION: &str =
    "This workspace has several solutions: choose one first (Open Solution…)";

impl Workspace {
    /// The workspace's solutions, relative to its root.
    pub(super) fn dotnet_solutions(&self) -> Vec<String> {
        let top = crate::pack::root_files(&self.root);
        solutions_among(
            top.iter()
                .chain(self.file_index.entries())
                .map(String::as_str),
        )
    }

    /// The setting's value: the chosen solution as written.
    pub(super) fn dotnet_chosen(&self, cx: &App) -> Option<String> {
        settings::workspace_value(cx, &self.root, SOLUTION_KEY)
            .and_then(|v| v.as_str())
            .map(str::to_string)
    }

    /// The solution the actions mean (`active_solution`: the chosen one,
    /// else the only one), absolute: rung 6's packages' check and EF
    /// Core's commands go by it too.
    pub(super) fn dotnet_active_solution(&self, cx: &App) -> Option<PathBuf> {
        let solutions = self.dotnet_solutions();
        let chosen = self.dotnet_chosen(cx);
        active_solution(chosen.as_deref(), &solutions)
            .ok()
            .map(|s| self.root.join(s))
    }

    /// Whether the .NET build tool is here; else the action is passed on.
    fn dotnet_answers(&self, cx: &mut Context<Self>) -> bool {
        let answers = self
            .present
            .build_tools()
            .iter()
            .any(|t| t.id == weep_dotnet::DOTNET.id);
        if !answers {
            cx.propagate();
        }
        answers
    }

    /// Writes the choice (or takes it away), reads the build tool's
    /// projects again and tells the servers.
    fn dotnet_choose(&mut self, solution: Option<String>, cx: &mut Context<Self>) {
        let value = solution.map(serde_json::Value::String);
        settings::set_workspace_value(&self.root, SOLUTION_KEY, value, cx);
        self.build_projects_read_again(cx);
        self.projects_indexed();
        cx.notify();
    }

    /// `dotnet/open-solution`: the workspace's solutions in a list, the
    /// chosen one marked; Enter chooses.
    fn dotnet_open_solution(
        &mut self,
        _: &DotnetOpenSolution,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.dotnet_answers(cx) {
            return;
        }
        let solutions = self.dotnet_solutions();
        if solutions.is_empty() {
            self.notify(Level::Info, NO_SOLUTION, None, cx);
            return;
        }
        let chosen = self.dotnet_chosen(cx);
        let active = active_solution(chosen.as_deref(), &solutions)
            .ok()
            .filter(|_| chosen.is_some())
            .map(str::to_string);
        let rows: Vec<ListRow> = solutions
            .iter()
            .map(|path| {
                let (dir, name) = match path.rsplit_once('/') {
                    Some((dir, name)) => (Some(dir), name),
                    None => (None, path.as_str()),
                };
                ListRow {
                    icon: Some(SOLUTION_ICON),
                    text: name.to_string().into(),
                    detail: dir.map(|d| d.to_string().into()),
                    right: (active.as_deref() == Some(path.as_str())).then(|| "active".into()),
                    dirty: false,
                }
            })
            .collect();
        let popup = cx.new(|cx| ListPopup::new("Solutions", rows, cx));
        cx.subscribe(&popup, move |this, popup, event: &ListPopupEvent, cx| {
            if !this.list_hosted(&popup) {
                return;
            }
            this.unhost_list();
            // The active tab's focus, or with none the tree's or the empty
            // split's: the keys keep a path where no editor is open.
            let rest = this.active_focus_handle(cx);
            this.focus_later(rest, cx);
            if let ListPopupEvent::Open(ix) = event {
                if let Some(solution) = solutions.get(*ix) {
                    this.dotnet_choose(Some(solution.clone()), cx);
                }
            }
            cx.notify();
        })
        .detach();
        let handle = popup.read(cx).focus_handle(cx);
        self.host_list(popup);
        self.focus_later(handle, cx);
        cx.notify();
    }

    /// `dotnet/set-solution`: the solution selected in Files, or the
    /// active tab's, becomes the active one.
    fn dotnet_set_solution(
        &mut self,
        _: &DotnetSetSolution,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.dotnet_answers(cx) {
            return;
        }
        let file = self.target_file(window, cx);
        let solution = file
            .as_deref()
            .filter(|f| weep_run::dotnet::solution::is_solution(f))
            .and_then(|f| f.strip_prefix(&self.root).ok())
            .map(|rel| weep_run::dotnet::relative(&self.root.join(rel), &self.root));
        match solution {
            Some(solution) => self.dotnet_choose(Some(solution), cx),
            None => self.notify(
                Level::Info,
                "Select a solution file of this workspace first",
                None,
                cx,
            ),
        }
    }

    /// `dotnet/close-active-solution`: no solution is chosen any more.
    fn dotnet_close_solution(
        &mut self,
        _: &DotnetCloseSolution,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dotnet_answers(cx) && self.dotnet_chosen(cx).is_some() {
            self.dotnet_choose(None, cx);
        }
    }

    /// Runs `action` (a `weep.dotnet-build` row's) on the active solution.
    fn dotnet_on_solution(&mut self, action: &str, label: &str, cx: &mut Context<Self>) {
        if !self.dotnet_answers(cx) {
            return;
        }
        let solutions = self.dotnet_solutions();
        let chosen = self.dotnet_chosen(cx);
        match active_solution(chosen.as_deref(), &solutions) {
            Ok(solution) => {
                let target = self.root.join(solution);
                self.dotnet_run(&target, action, label, cx);
            }
            Err(NoSolution::None) => self.notify(Level::Info, NO_SOLUTION, None, cx),
            Err(NoSolution::Several) => self.notify(Level::Info, CHOOSE_SOLUTION, None, cx),
        }
    }

    /// A `weep.dotnet-build` row doing `action` to `target`, run.
    fn dotnet_run(&mut self, target: &Path, action: &str, label: &str, cx: &mut Context<Self>) {
        let stem = target
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let row =
            weep_run::dotnet::build_row(&format!("{label} {stem}"), target, &self.root, action);
        if let Some(config) = cargo::run_config(&row) {
            self.run_generated(config, cx);
        }
    }

    fn dotnet_build_solution(
        &mut self,
        _: &DotnetBuildSolution,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dotnet_on_solution("build", "Build", cx);
    }

    fn dotnet_rebuild_solution(
        &mut self,
        _: &DotnetRebuildSolution,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dotnet_on_solution("rebuild", "Rebuild", cx);
    }

    fn dotnet_clean_solution(
        &mut self,
        _: &DotnetCleanSolution,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dotnet_on_solution("clean", "Clean", cx);
    }

    /// `dotnet/solution/build-project`: the project file at hand, else the
    /// project the file at hand is in.
    fn dotnet_build_project(
        &mut self,
        _: &DotnetBuildProject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.dotnet_answers(cx) {
            return;
        }
        let file = self.target_file(window, cx);
        let project = file.as_deref().and_then(|f| {
            if weep_dotnet::project::is_project_file(f) {
                Some(f.to_path_buf())
            } else {
                weep_run::dotnet::project_of(f, &self.root)
            }
        });
        match project {
            Some(project) => self.dotnet_run(&project, "build", "Build", cx),
            None => self.notify(Level::Info, "This file is in no project", None, cx),
        }
    }

    /// `weep/dotnet/restore`: the active solution restored. The user's
    /// act: the one start of the pack that fetches.
    fn dotnet_restore(&mut self, _: &DotnetRestore, _: &mut Window, cx: &mut Context<Self>) {
        self.dotnet_on_solution("restore", "Restore", cx);
    }

    /// A notice that may be a not-restored one (`weep_run::dotnet`'s
    /// words, a server's): said with a "Restore" link where it names a
    /// solution or project that is there and the .NET build tool is here,
    /// else as it is.
    pub(super) fn notify_restorable(
        &mut self,
        level: Level,
        title: impl Into<SharedString>,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let title = title.into();
        if !self.offer_restore(level, title.clone(), &text, cx) {
            self.notify(level, title, Some(text), cx);
        }
    }

    /// [`Workspace::notify_restorable`]'s card with its Restore link,
    /// where `text` names a project to restore and its build tool is
    /// here; `false`, and nothing shown, for any other words.
    pub(super) fn offer_restore(
        &mut self,
        level: Level,
        title: SharedString,
        text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let here = self
            .present
            .build_tools()
            .iter()
            .any(|t| t.id == weep_dotnet::DOTNET.id);
        let Some(target) = weep_run::dotnet::restore_target(text).filter(|_| here) else {
            return false;
        };
        let text = text.to_string();
        let ws = cx.entity().downgrade();
        let restore: crate::notifications::LinkFn = std::rc::Rc::new(move |_, cx| {
            let target = target.clone();
            let _ = ws.update(cx, |this, cx| {
                this.dotnet_run(&target, "restore", "Restore", cx)
            });
        });
        self.notifications.update(cx, |n, cx| {
            // Shown whole: the path comes first in these words, and a card
            // cut at three lines would lose what to do about it.
            let id = n.push_linked(level, title, Some(text), ("Restore".into(), restore), cx);
            n.show_whole(id);
        });
        true
    }

    /// Fleet's two build keys laid on a `weep.dotnet-build` row's command:
    /// `dotnet.build.restoreBeforeBuild` (the user's own settings alone: a
    /// workspace's file cannot make a build fetch) and
    /// `dotnet.build.parallelProcessCount`.
    pub(super) fn dotnet_build_settings(command: &mut weep_run::Command, cx: &App) {
        let user = Self::settings(cx);
        let restore = user
            .bool("dotnet.build.restoreBeforeBuild")
            .unwrap_or(false);
        let parallel = user
            .get("dotnet.build.parallelProcessCount")
            .and_then(|v| v.as_u64())
            .and_then(|n| u32::try_from(n).ok());
        weep_run::dotnet::apply_build_settings(
            &mut command.args,
            &mut command.env,
            restore,
            parallel,
        );
        // What the run tab shows is the line as it runs.
        command.display = std::iter::once(command.program.as_str())
            .chain(command.args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ");
    }
}

/// The build tool's own icon (`weep_dotnet::project::WORDS`), for a
/// list's row.
const SOLUTION_ICON: &str = "weep/dotnet";
