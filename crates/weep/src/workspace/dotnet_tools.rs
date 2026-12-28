//! The C# and F# pack's rung 6 in the workspace (`docs/csharp.md`, "Rung 6:
//! F# Interactive, EF, packages, the fix's preview"), F# Interactive aside
//! (`workspace/repl.rs`); the IL and decompiled views and the JSON paste
//! are `workspace/dotnet_views.rs`:
//!
//! - **The packages' check** (`weep/dotnet/packages/check`,
//!   `weep/dotnet/packages/jump-to-tool`, the build tool's "Check
//!   Packages" on a solution or a project, the tool "NuGet Packages",
//!   `packages_tool.rs`): `dotnet list <target> package` three times
//!   (`weep_run::dotnet::packages`), on the user's act alone, only while
//!   `weep.nuget.registryLookups` is on in the user's own settings
//!   (decision 8, rule 4) and only for a target whose package sources are
//!   nuget.org alone, the package help's rule (`weep_dotnet::nuget::feed`).
//!   The target: the node clicked; else the active solution (rung 5's:
//!   the chosen one, else the only one), else the active file's project,
//!   else the one project, else the user's choice among them in the
//!   prompt. Vulnerable and deprecated packages also go to the Problems
//!   tool, on their reference's line, with NuGet's own audit codes for a
//!   vulnerability (`NU1901` to `NU1904`).
//! - **EF Core's commands** (`weep/dotnet/ef/*`, `weep_run::dotnet::ef`):
//!   the project among those that reference EF Core, of the active
//!   solution's where there is one (chosen in the prompt when there are
//!   several), the command's argument typed in the prompt, `database
//!   drop` asked first in Fleet's confirm dialog; then a run tab with the
//!   startup project's build (`--no-restore`, under rung 5's guard) and
//!   `dotnet-ef`.
//! - **A .NET tool that is missing** (`dotnet-ef`, `ilspycmd`): said with
//!   its install line and, on the click, installed into WEEP's folder
//!   (`tools/<tool>`, `weep_run::dotnet::tool_folder`) through `dotnet
//!   tool install --tool-path` (decision 9): one rule and one routine for
//!   both.
//!
//! The packages' check waits for a solution or project file or a C# or F#
//! file, the rest for a C# or F# file (`pack::LANGUAGE_ACTIONS`,
//! `LANGUAGE_TOOLS`).

use super::*;
use crate::dialog::DialogButton;
use crate::packages_tool::{PackagesEvent, PackagesTool};
use crate::popup::DotnetPrompt;
use crate::problem_store::{Entry as ProblemEntry, ServerKey};
use crate::run_tool::RunStep;
use gpui::Task;
use std::collections::BTreeMap;
use std::rc::Rc;
use weep_run::dotnet::ef::{self, Command as EfCommand};
use weep_run::dotnet::packages::{self, Check};

/// The Problems tool's name for what the check found (its "server").
const PROBLEMS_SOURCE: &str = "NuGet";

pub(super) struct DotnetState {
    pub(super) packages: Entity<PackagesTool>,
    /// The files the last check put problems on.
    published: Vec<PathBuf>,
    checking: Option<Task<()>>,
    /// The .NET tools being installed into WEEP's folder, each once.
    installing: std::collections::HashSet<&'static str>,
}

impl DotnetState {
    pub(super) fn new(root: PathBuf, cx: &mut App) -> DotnetState {
        DotnetState {
            packages: cx.new(|cx| PackagesTool::new(root, cx)),
            published: Vec::new(),
            checking: None,
            installing: Default::default(),
        }
    }
}

pub(super) fn actions(d: Div, cx: &Context<Workspace>) -> Div {
    d.on_action(cx.listener(Workspace::dotnet_packages_jump_to_tool))
        .on_action(cx.listener(Workspace::dotnet_packages_check))
        .on_action(cx.listener(|this, _: &DotnetEfMigrationsAdd, w, cx| {
            this.dotnet_ef(EfCommand::MigrationsAdd, w, cx)
        }))
        .on_action(cx.listener(|this, _: &DotnetEfMigrationsList, w, cx| {
            this.dotnet_ef(EfCommand::MigrationsList, w, cx)
        }))
        .on_action(cx.listener(|this, _: &DotnetEfMigrationsRemove, w, cx| {
            this.dotnet_ef(EfCommand::MigrationsRemove, w, cx)
        }))
        .on_action(cx.listener(|this, _: &DotnetEfMigrationsScript, w, cx| {
            this.dotnet_ef(EfCommand::MigrationsScript, w, cx)
        }))
        .on_action(cx.listener(|this, _: &DotnetEfDatabaseUpdate, w, cx| {
            this.dotnet_ef(EfCommand::DatabaseUpdate, w, cx)
        }))
        .on_action(cx.listener(|this, _: &DotnetEfDatabaseDrop, w, cx| {
            this.dotnet_ef(EfCommand::DatabaseDrop, w, cx)
        }))
        .on_action(cx.listener(|this, _: &DotnetEfDbContextList, w, cx| {
            this.dotnet_ef(EfCommand::DbContextList, w, cx)
        }))
        .on_action(cx.listener(|this, _: &DotnetEfDbContextInfo, w, cx| {
            this.dotnet_ef(EfCommand::DbContextInfo, w, cx)
        }))
}

/// The solution and project files among the index's entries (not under
/// `bin` or `obj`), solutions first, each kind by path.
fn targets(root: &Path, entries: &[String]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut solutions = Vec::new();
    let mut projects = Vec::new();
    for e in entries {
        let path = Path::new(e);
        if path
            .components()
            .any(|c| matches!(c.as_os_str().to_str(), Some("bin" | "obj")))
        {
            continue;
        }
        match path.extension().and_then(|x| x.to_str()) {
            Some("sln" | "slnx") => solutions.push(root.join(path)),
            Some("csproj" | "fsproj") => projects.push(root.join(path)),
            _ => {}
        }
    }
    solutions.sort();
    projects.sort();
    (solutions, projects)
}

/// The folder of WEEP's own install of the .NET tool `tool`
/// (`<config>/tools/<tool>`: the one rule for a `dotnet tool` that is no
/// server).
pub(super) fn own_tool_folder(tool: &str) -> Option<PathBuf> {
    Some(weep_run::dotnet::tool_folder(
        &weep_settings::weep_config_dir()?,
        tool,
    ))
}

/// The NuGet audit code of a vulnerability's severity (NuGet's own:
/// `NU1901` low to `NU1904` critical).
fn audit_code(severity: &str) -> Option<String> {
    let n = packages::severity_rank(severity);
    (n > 0).then(|| format!("NU190{n}"))
}

impl Workspace {
    pub(super) fn init_dotnet_tools(&mut self, cx: &mut Context<Self>) {
        let tool = self.dotnet.packages.clone();
        cx.subscribe(&tool, |this, _, event: &PackagesEvent, cx| match event {
            PackagesEvent::Check => this.packages_check_now(None, cx),
            PackagesEvent::Open(project, id) => {
                let (path, line) = packages::place(project, id);
                this.record_history(cx);
                this.open_path(path.clone(), false, cx);
                let shown = this.active_editor().cloned().filter(|e| {
                    e.read(cx).document.read(cx).path.as_deref() == Some(path.as_path())
                });
                if let Some(editor) = shown {
                    editor.update(cx, |e, cx| e.goto(line, 0, cx));
                    this.focus_active_editor(cx);
                }
            }
            PackagesEvent::EditSettings => {
                let path = settings::settings_file(cx);
                this.open_own_file(path, "{\n}\n", cx);
            }
        })
        .detach();
    }

    /// Opens the prompt now when the window is at hand, else once the
    /// current update is over (after another prompt's answer, a tool's
    /// button).
    pub(super) fn prompt_later(
        &mut self,
        window: Option<&mut Window>,
        kind: PromptKind,
        items: Vec<SharedString>,
        cx: &mut Context<Self>,
    ) {
        if let Some(window) = window {
            self.open_prompt(kind, "", items, window, cx);
            return;
        }
        let handle = self.window;
        let ws = cx.entity();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                ws.update(cx, |ws, cx| ws.open_prompt(kind, "", items, window, cx));
            });
        });
    }

    fn dotnet_here(&self) -> bool {
        self.present.has_language("csharp") || self.present.has_language("fsharp")
    }

    /// Whether the packages' check is offered here: a C# or F# file, or a
    /// solution or project file (the build tool's "Check Packages").
    fn packages_here(&self) -> bool {
        self.present.offers(Tool::DotnetPackages)
    }

    /// The build tool's "Check Packages" on a solution's or a project's
    /// row: the tool shown and that node checked, once the current
    /// update is over (the click came from the build tool's tool).
    pub(super) fn packages_check_node(&mut self, target: PathBuf, cx: &mut Context<Self>) {
        if !self.packages_here() {
            return;
        }
        let handle = self.window;
        let ws = cx.entity();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                ws.update(cx, |ws, cx| {
                    ws.jump_to_tool(Tool::DotnetPackages, window, cx);
                    if !ws.dotnet.packages.read(cx).running() {
                        ws.packages_check_target(target, cx);
                    }
                });
            });
        });
    }

    fn dotnet_packages_jump_to_tool(
        &mut self,
        _: &DotnetPackagesJumpToTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.packages_here() {
            self.jump_to_tool(Tool::DotnetPackages, window, cx);
        }
    }

    /// The tool shown and its target checked (chosen first when it is
    /// not plain).
    fn dotnet_packages_check(
        &mut self,
        _: &DotnetPackagesCheck,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.packages_here() {
            return;
        }
        self.jump_to_tool(Tool::DotnetPackages, window, cx);
        self.packages_check_now(Some(window), cx);
    }

    /// The target the rule gives, without asking: the active solution
    /// (rung 5's `weep.dotnet.solution`, else the only one), else the
    /// active file's project, else the one project. `Err` holds what to
    /// choose among (empty: nothing to check).
    fn packages_target(&self, cx: &App) -> Result<PathBuf, Vec<PathBuf>> {
        let (solutions, projects) = targets(&self.root, self.file_index.entries());
        // A filter (`.slnf`) is not a target: its solution is.
        let active = self
            .dotnet_active_solution(cx)
            .filter(|s| solutions.contains(s));
        if let Some(solution) = active {
            return Ok(solution);
        }
        let active = self
            .active_editor()
            .and_then(|e| e.read(cx).document.read(cx).path.clone())
            .and_then(|p| weep_run::dotnet::project_of(&p, &self.root));
        if let Some(project) = active {
            return Ok(project);
        }
        if let ([], [one]) = (solutions.as_slice(), projects.as_slice()) {
            return Ok(one.clone());
        }
        Err(solutions.into_iter().chain(projects).collect())
    }

    /// Runs the check of the tool's target, deciding the target first
    /// (asking in the prompt when the rule cannot, `window` given).
    fn packages_check_now(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        if self.dotnet.packages.read(cx).running() {
            return;
        }
        if !Self::settings(cx).weep_nuget_registry_lookups() {
            self.dotnet.packages.update(cx, |t, cx| t.set_off(cx));
            return;
        }
        let target = match self.dotnet.packages.read(cx).target() {
            Some(t) if t.exists() => t.to_path_buf(),
            _ => match self.packages_target(cx) {
                Ok(t) => t,
                Err(choices) if choices.is_empty() => {
                    self.notify_error(
                        "Nothing to check",
                        "The workspace holds no solution or project file".into(),
                        cx,
                    );
                    return;
                }
                Err(choices) => {
                    let items = choices
                        .iter()
                        .map(|p| weep_run::dotnet::relative(p, &self.root).into())
                        .collect();
                    let kind =
                        PromptKind::Dotnet(DotnetPrompt::PackagesTarget { targets: choices });
                    self.prompt_later(window, kind, items, cx);
                    return;
                }
            },
        };
        self.packages_check_target(target, cx);
    }

    fn packages_check_target(&mut self, target: PathBuf, cx: &mut Context<Self>) {
        // The clicked node's check is behind the same key.
        if !Self::settings(cx).weep_nuget_registry_lookups() {
            self.dotnet.packages.update(cx, |t, cx| {
                t.set_target(target.clone(), cx);
                t.set_off(cx)
            });
            return;
        }
        // The package help's rule (rung 5): only nuget.org is asked. A
        // target whose `NuGet.Config` chain names another source, or not
        // nuget.org, is not checked: `dotnet list package` would ask
        // that source.
        let dir = target.parent().unwrap_or(&self.root).to_path_buf();
        let user = weep_dotnet::nuget::user_config();
        if let weep_dotnet::nuget::Feed::Refused(why) =
            weep_dotnet::nuget::feed(&dir, user.as_deref())
        {
            self.dotnet.packages.update(cx, |t, cx| {
                t.set_target(target.clone(), cx);
                t.set_refused(cx)
            });
            self.notify(Level::Info, "Packages not checked", Some(why), cx);
            return;
        }
        self.toolchains_before_start(cx);
        self.dotnet.packages.update(cx, |t, cx| {
            t.set_target(target.clone(), cx);
            t.set_running(0, cx);
        });
        let root = self.root.clone();
        let resolved = weep_toolchain::resolve::<&str>(Path::new("dotnet"), &[], &root);
        let dotnet = resolved.spawned(None);
        let mut env: Vec<(String, String)> = resolved
            .env
            .iter()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.to_string_lossy().into_owned(),
                )
            })
            .collect();
        // WEEP's .NET environment and rung 5's guard (D.12): the line says
        // `--no-restore` and evaluates the target.
        let line = packages::args(&target, Check::Outdated);
        env.extend(weep_run::dotnet::line_environment(&line, &dir));
        let tool = self.dotnet.packages.clone();
        self.dotnet.checking = Some(cx.spawn(async move |this, cx| {
            let mut findings = Vec::new();
            let mut problems: Vec<packages::Problem> = Vec::new();
            for (done, check) in Check::ALL.into_iter().enumerate() {
                let (dotnet, target, env) = (dotnet.clone(), target.clone(), env.clone());
                let result = cx
                    .background_spawn(async move { packages::run(&dotnet, &target, check, &env) })
                    .await;
                match result {
                    Ok(report) => {
                        findings.extend(report.findings);
                        for p in report.problems {
                            if !problems.contains(&p) {
                                problems.push(p);
                            }
                        }
                    }
                    Err(e) => problems.push(packages::Problem {
                        project: None,
                        error: true,
                        text: e,
                    }),
                }
                tool.update(cx, |t, cx| t.set_running(done + 1, cx));
            }
            let rows = packages::rows(&findings);
            let _ = this.update(cx, |this, cx| {
                this.publish_package_problems(&rows, cx);
                this.dotnet
                    .packages
                    .update(cx, |t, cx| t.set_found(rows, problems, cx));
                this.dotnet.checking = None;
            });
        }));
    }

    /// The vulnerable and deprecated packages as problems on their
    /// reference's line; the last check's go.
    fn publish_package_problems(&mut self, rows: &[packages::Row], cx: &mut Context<Self>) {
        let mut by_file: BTreeMap<PathBuf, Vec<ProblemEntry>> = BTreeMap::new();
        for row in rows.iter().filter(|r| r.is_problem()) {
            let Some(message) = row.problem_text() else {
                continue;
            };
            let (file, line) = packages::place(&row.project, &row.id);
            let code = row
                .vulnerabilities
                .iter()
                .map(|(s, _)| s.as_str())
                .max_by_key(|s| packages::severity_rank(s))
                .and_then(audit_code);
            by_file.entry(file).or_default().push(ProblemEntry {
                line: line as u32,
                column: 0,
                severity: crate::document::Severity::Warning,
                message,
                source: PROBLEMS_SOURCE.into(),
                code,
            });
        }
        let key: ServerKey = (PROBLEMS_SOURCE.to_string(), self.root.clone());
        let mut changed = false;
        for old in std::mem::take(&mut self.dotnet.published) {
            if !by_file.contains_key(&old) {
                changed |= self
                    .problems
                    .store
                    .publish(&old, key.clone(), false, Vec::new());
            }
        }
        for (file, entries) in by_file {
            changed |= self
                .problems
                .store
                .publish(&file, key.clone(), false, entries);
            self.dotnet.published.push(file);
        }
        if changed {
            self.problems_changed(cx);
        }
    }

    // ---- EF Core ----------------------------------------------------------------

    /// The projects EF Core's commands choose among, against the root:
    /// the active solution's (rung 5's) where there is one and it lists
    /// any, else every project file of the index.
    fn ef_index_projects(&self, cx: &App) -> Vec<String> {
        let listed: Vec<String> = self
            .dotnet_active_solution(cx)
            .and_then(|s| weep_run::dotnet::solution::projects(&s).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p.path.is_file())
            .filter_map(|p| {
                let rel = p.path.strip_prefix(&self.root).ok()?;
                Some(rel.to_string_lossy().replace('\\', "/"))
            })
            .collect();
        if !listed.is_empty() {
            return listed;
        }
        self.file_index
            .entries()
            .iter()
            .filter(|e| e.ends_with(".csproj") || e.ends_with(".fsproj"))
            .cloned()
            .collect()
    }

    /// An EF Core command: its project (asked when several), then its
    /// argument or the confirmation, then its run.
    fn dotnet_ef(&mut self, command: EfCommand, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dotnet_here() {
            return;
        }
        let index = self.ef_index_projects(cx);
        let refs: Vec<&str> = index.iter().map(String::as_str).collect();
        let projects = ef::ef_projects(&self.root, &refs);
        match projects.as_slice() {
            [] => self.notify_error(
                command.title().trim_end_matches("..."),
                "No project in the workspace references Entity Framework Core".into(),
                cx,
            ),
            [one] => self.ef_project_chosen(command, one.clone(), Some(window), cx),
            _ => {
                let items = projects
                    .iter()
                    .map(|p| weep_run::dotnet::relative(p, &self.root).into())
                    .collect();
                let kind = PromptKind::Dotnet(DotnetPrompt::EfProject { command, projects });
                self.open_prompt(kind, "", items, window, cx);
            }
        }
    }

    fn ef_project_chosen(
        &mut self,
        command: EfCommand,
        project: PathBuf,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if command.ask().is_some() {
            let kind = PromptKind::Dotnet(DotnetPrompt::EfArguments { command, project });
            self.prompt_later(window, kind, Vec::new(), cx);
            return;
        }
        if command.confirms() {
            let name = weep_run::dotnet::relative(&project, &self.root);
            self.confirm(
                "Drop the database?".into(),
                Some(
                    format!(
                        "dotnet-ef deletes the database {name}'s DbContext connects to. This cannot be undone"
                    )
                    .into(),
                ),
                vec![
                    DialogButton::primary("Drop Database"),
                    DialogButton::secondary("Cancel"),
                ],
                cx,
                move |this, choice, cx| {
                    if choice == 0 {
                        this.ef_run(command, project, Vec::new(), cx);
                    }
                },
            );
            // Enter cancels: the owner's choice for what cannot be undone.
            if let Some(dialog) = self.dialog.clone() {
                dialog.update(cx, |dialog, cx| dialog.focus_button(1, cx));
            }
            return;
        }
        self.ef_run(command, project, Vec::new(), cx);
    }

    /// The prompt answered (a list's row, a field's text).
    pub(super) fn dotnet_prompt_confirmed(
        &mut self,
        asked: DotnetPrompt,
        text: String,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        match asked {
            DotnetPrompt::PackagesTarget { targets } => {
                if let Some(target) = targets.get(index) {
                    self.packages_check_target(target.clone(), cx);
                }
            }
            DotnetPrompt::EfProject { command, projects } => {
                if let Some(project) = projects.get(index) {
                    self.ef_project_chosen(command, project.clone(), None, cx);
                }
            }
            DotnetPrompt::EfArguments { command, project } => {
                let words = ef::prompt_words(&text);
                if words.is_empty() && command.ask().is_some_and(|a| a.required) {
                    return;
                }
                self.ef_run(command, project, words, cx);
            }
        }
    }

    /// The build and the command in a run tab of their own; a missing
    /// `dotnet-ef` said with its install line and link.
    fn ef_run(
        &mut self,
        command: EfCommand,
        project: PathBuf,
        words: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        self.toolchains_before_start(cx);
        let own = own_tool_folder(ef::TOOL);
        let dir = project.parent().map(Path::to_path_buf).unwrap_or_default();
        let path = std::env::var_os("PATH");
        let Some(program) = ef::find(&dir, own.as_deref(), path.as_deref()) else {
            self.ef_missing(cx);
            return;
        };
        let index = self.ef_index_projects(cx);
        let refs: Vec<&str> = index.iter().map(String::as_str).collect();
        let startup = ef::startup_for(&project, &self.root, &refs);
        let [build, run] = ef::steps(command, &project, &startup, &words, &program);
        let name = command.title().trim_end_matches("...").to_string();
        let kind = weep_run::dotnet::PROJECT.to_string();
        let steps = vec![
            RunStep {
                name: name.clone(),
                kind: kind.clone(),
                command: build.command(&self.root),
            },
            RunStep {
                name,
                kind,
                command: run.command(&self.root),
            },
        ];
        self.start_run_steps(steps, cx);
    }

    fn ef_missing(&mut self, cx: &mut Context<Self>) {
        self.dotnet_tool_missing(ef::TOOL, ef::missing_words(), cx);
    }

    /// A .NET tool WEEP runs and did not find: said with `text` (its
    /// install line) and, where `dotnet` is on `PATH`, a link that
    /// installs it into WEEP's folder.
    pub(super) fn dotnet_tool_missing(
        &mut self,
        tool: &'static str,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let title = format!("{tool} is missing");
        let can_install = own_tool_folder(tool).is_some()
            && weep_toolchain::find_on("dotnet", std::env::var_os("PATH").as_deref()).is_some();
        if !can_install {
            self.notify(Level::Error, title, Some(text), cx);
            return;
        }
        let weak = cx.weak_entity();
        let install: crate::notifications::LinkFn = Rc::new(move |_, cx| {
            let _ = weak.update(cx, |this, cx| this.install_dotnet_tool(tool, cx));
        });
        self.notifications.update(cx, |n, cx| {
            let link = (super::smart::install::INSTALL_LINK.into(), install);
            // Shown whole, as a missing adapter's card: the install lines
            // are the message's end.
            let id = n.push_linked(Level::Error, title, Some(text), link, cx);
            n.show_whole(id);
        });
    }

    /// The link's click: `dotnet tool install --tool-path` into WEEP's
    /// folder (`tools/<tool>`), once at a time, off the main thread, in
    /// that folder, under WEEP's .NET environment.
    fn install_dotnet_tool(&mut self, tool: &'static str, cx: &mut Context<Self>) {
        let Some(folder) = own_tool_folder(tool) else {
            return;
        };
        let Some(dotnet) = weep_toolchain::find_on("dotnet", std::env::var_os("PATH").as_deref())
        else {
            return;
        };
        if !self.dotnet.installing.insert(tool) {
            return;
        }
        self.notify(Level::Info, format!("Installing {tool}..."), None, cx);
        let env = weep_toolchain::environment_of("dotnet");
        cx.spawn(async move |this, cx| {
            let shown = dotnet.display().to_string();
            let done = cx
                .background_spawn(async move {
                    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
                    let mut command = std::process::Command::new(&dotnet);
                    command
                        .args(weep_run::dotnet::tool_install_args(&folder, tool))
                        .current_dir(&folder)
                        .stdin(std::process::Stdio::null());
                    for (name, value) in &env {
                        match value {
                            Some(value) => command.env(name, value),
                            None => command.env_remove(name),
                        };
                    }
                    weep_toolchain::no_window(&mut command);
                    command.output().map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.dotnet.installing.remove(tool);
                let failed = format!("{tool} was not installed");
                match done {
                    Ok(out) if out.status.success() => {
                        this.notify(Level::Success, format!("Installed {tool}"), None, cx)
                    }
                    Ok(out) => {
                        let mut text = String::from_utf8_lossy(&out.stderr).into_owned();
                        text.push_str(&String::from_utf8_lossy(&out.stdout));
                        let text =
                            super::smart::install::failure_text(&shown, out.status.code(), &text);
                        this.notify_error(&failed, text, cx);
                    }
                    Err(e) => this.notify_error(&failed, format!("{shown}: {e}"), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solutions_and_projects_outside_the_build_folders() {
        let entries: Vec<String> = [
            "b/B.fsproj",
            "All.slnx",
            "a/A.csproj",
            "a/obj/A.csproj",
            "a/bin/Debug/x.sln",
            "README.md",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let root = Path::new("/w");
        let (solutions, projects) = targets(root, &entries);
        assert_eq!(solutions, [PathBuf::from("/w/All.slnx")]);
        assert_eq!(
            projects,
            [
                PathBuf::from("/w/a/A.csproj"),
                PathBuf::from("/w/b/B.fsproj")
            ]
        );
    }

    /// The join: rung 5's package help and rung 6's check go by one key,
    /// and a .NET tool of WEEP's own has one folder rule.
    #[test]
    fn the_check_and_the_help_go_by_one_key() {
        let help = weep_dotnet::manifest_help("dotnet").unwrap();
        let text = format!(r#"{{"{}": true}}"#, help.lookups_key);
        let on = weep_settings::Settings::parse(&text).unwrap();
        assert!(on.weep_nuget_registry_lookups());
        let off = weep_settings::Settings::parse("{}").unwrap();
        assert!(!off.weep_nuget_registry_lookups());
        let config = Path::new("/c");
        for tool in [ef::TOOL, weep_run::dotnet::ilspy::PROGRAM] {
            assert_eq!(
                weep_run::dotnet::tool_folder(config, tool),
                config.join("tools").join(tool)
            );
        }
    }

    #[test]
    fn a_vulnerabilitys_code_is_nugets_own() {
        assert_eq!(audit_code("Low").as_deref(), Some("NU1901"));
        assert_eq!(audit_code("Moderate").as_deref(), Some("NU1902"));
        assert_eq!(audit_code("High").as_deref(), Some("NU1903"));
        assert_eq!(audit_code("Critical").as_deref(), Some("NU1904"));
        assert_eq!(audit_code("unknown"), None);
    }
}
