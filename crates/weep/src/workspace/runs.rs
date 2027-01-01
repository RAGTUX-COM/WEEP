//! Run configurations in the workspace (M6): `.weep/run.json` (Fleet's
//! `.fleet/run.json` while `.weep` has none, `weep_folder`) read through
//! `weep-run`, the Run & Debug popup (`run-and-debug`), `run/run-in-context`
//! (the configuration at the caret in run.json, or of the source file's run
//! icon on the caret's row, else the last run),
//! `run/rerun`, `stop-run-configurations` and `run/stop` (which run they
//! mean among the run tabs and the Tests tool's: [`to_rerun`],
//! [`to_stop`]), the gutter's run
//! icons, "Edit Run Configurations..." and `run/delete-configuration`; one
//! run tool tab per started configuration in the bottom panel. The popup's
//! Debug button and Alt+Enter hand a row to `debug.rs` (M8), whose session
//! shows its build and output in a run tab of its own (batch 13).
//!
//! `dependsOn` and `allowParallelRun`, as Fleet 1.48 does them (the
//! run-port probe, `docs/fleet-probe.md`): a start runs the row's
//! dependencies first ([`weep_run::run_order`]) in one run tab, one after
//! another, the row last; a step that fails ends the chain there (WEEP's
//! departure: Fleet goes on; `run_tool`), so a failed dependency of a
//! debugged row starts no session; Stop (`run/stop`, the tab's button,
//! `stop-run-configurations`, closing the tab, the window or the app)
//! starts nothing more; Rerun orders the row again from run.json.
//! A row whose order has a cycle or an unknown name starts nothing and
//! says why (the popup greys it). Starting a row that may not run in
//! parallel while it runs (itself or as anything's dependency) asks "Stop
//! and Rerun", and the running tab takes the new start; a row that may
//! gets a tab of its own. Debugging a row runs its dependencies the same
//! way, then starts the session; a test configuration's run its
//! dependencies the same way, then the Tests tool's run.

use super::*;
use crate::debugger::DebugSession;
use crate::dialog::DialogButton;
use crate::menu::{MenuEntry, MenuIcon};
use crate::run_icons::Generated;
use crate::run_popup::{GutterClick, GutterRunRow, RunPopup, RunPopupEvent};
use crate::run_tool::{RunStep, RunView, RunViewEvent, Then};
use weep_run::{Command, RunConfig, RunFile};

/// A run tab as a start sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TabNow {
    id: usize,
    /// The configuration it runs now, while it runs.
    running: Option<String>,
    /// The name it was started for ([`RunView::start_name`]).
    start_name: String,
}

/// Where a start goes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum StartTab {
    /// Tab `tab` runs `name`, which may not run in parallel: ask "Stop and
    /// Rerun", and on yes the start takes that tab.
    Ask {
        tab: usize,
        name: String,
    },
    /// A finished tab of the start's name.
    Reuse(usize),
    New,
}

/// Where a start of `chain` (the configurations it runs, each with its
/// `allowParallelRun`) goes. Fleet 1.48: `client` started while its
/// dependency `server` (no `allowParallelRun`) ran asked "Stop and Rerun
/// ‘server’" and ran the chain in `server`'s tab; `uses par` started while
/// `par` (`allowParallelRun: true`) ran opened a tab of its own with a
/// second `par`. A finished tab is reused as before (M6), by the
/// configuration's name, unless the target allows parallel runs; `target`
/// is `None` for a start that never reuses one.
fn start_tab(tabs: &[TabNow], chain: &[(&str, bool)], target: Option<(&str, bool)>) -> StartTab {
    for (name, parallel) in chain {
        if *parallel {
            continue;
        }
        if let Some(tab) = tabs.iter().find(|t| t.running.as_deref() == Some(*name)) {
            return StartTab::Ask {
                tab: tab.id,
                name: name.to_string(),
            };
        }
    }
    match target {
        Some((name, false)) => tabs
            .iter()
            .find(|t| t.running.is_none() && t.start_name == name)
            .map_or(StartTab::New, |t| StartTab::Reuse(t.id)),
        _ => StartTab::New,
    }
}

/// Fleet's question before it stops a running configuration that may not
/// run in parallel (its words and quotes, seen in 1.48).
fn stop_and_rerun_question(name: &str) -> (String, String) {
    (
        format!("Stop and Rerun \u{2018}{name}\u{2019}"),
        format!(
            "\u{2018}{name}\u{2019} is not allowed to run in parallel. \
             Do you want to stop the running one?"
        ),
    )
}

/// The title a start that cannot be made is said under.
fn cannot(then: Option<Then>) -> &'static str {
    match then {
        Some(Then::Debug) => "Cannot debug",
        _ => "Cannot run",
    }
}

/// A run `run/rerun` and `run/stop` can act on: a run tab (a
/// configuration's, a debug session's, a coverage run's), or the Tests
/// tool's run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunId {
    Tab(usize),
    Tests,
}

/// One as it is when the action is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RunNow {
    id: RunId,
    /// Its last start among all of them (`run_tool::next_start`).
    started: u64,
    running: bool,
    /// It has the keyboard.
    focused: bool,
    /// It is on screen: the front tab of an open panel or of a split.
    shown: bool,
}

/// What `run/rerun` starts again: the run with the keyboard, else the one
/// on screen started last, else the one started last of all, whatever its
/// kind. A start is the user's: a chain's later step and a run that fell
/// back to another form by itself are none.
fn to_rerun(runs: &[RunNow]) -> Option<RunId> {
    let last = |of: &dyn Fn(&&RunNow) -> bool| runs.iter().filter(of).max_by_key(|r| r.started);
    last(&|r| r.focused)
        .or_else(|| last(&|r| r.shown))
        .or_else(|| last(&|_| true))
        .map(|r| r.id)
}

/// What `run/stop` ends: the same order among those still running. But
/// with an ended run on screen and none running there, nothing: a second
/// press never ends what the user does not see.
fn to_stop(runs: &[RunNow]) -> Option<RunId> {
    let at_hand = |r: &RunNow| r.focused || r.shown;
    let seen = runs.iter().any(at_hand);
    let going: Vec<RunNow> = runs
        .iter()
        .filter(|r| r.running && (at_hand(r) || !seen))
        .copied()
        .collect();
    to_rerun(&going)
}

/// What a gutter run icon stands for.
#[derive(Clone)]
enum IconTarget {
    /// A configuration of run.json, by its index, read again as it starts.
    Row(usize),
    /// A source file's (M7), as it was when clicked: the icons may change
    /// while the menu is open.
    Source(Box<Generated>),
}

impl Workspace {
    /// run.json in both its places: `.weep`'s, the one written, and
    /// Fleet's, read while `.weep` has none.
    pub(super) fn run_file(&self) -> weep_folder::FilePaths {
        weep_folder::RUN.at(&self.root)
    }

    /// The run.json the configurations are read from.
    pub(super) fn run_file_path(&self) -> PathBuf {
        self.run_file().read()
    }

    /// The text of the open document of `path`, unsaved edits and all.
    fn open_text(&self, path: &Path, cx: &App) -> Option<String> {
        self.documents
            .iter()
            .find(|d| d.read(cx).path.as_deref() == Some(path))
            .map(|d| d.read(cx).buffer.text())
    }

    /// The configurations: the open document's text when run.json is open
    /// (unsaved edits count), else the file's. An absent file is an empty
    /// list. Then the rows the languages present offer beside them
    /// (`pack::offered_runs`: a .NET executable project's), which are in no
    /// file (their `line` is `None`) until one is edited.
    pub(super) fn run_configurations(&self, cx: &App) -> Result<Vec<RunConfig>, String> {
        let mut configs = self.run_file_configurations(cx)?;
        let offered = crate::pack::offered_runs(
            &self.root,
            self.file_index.entries(),
            &configs,
            &self.present,
        );
        configs.extend(offered);
        Ok(configs)
    }

    /// run.json's own rows (see [`Workspace::run_configurations`]).
    fn run_file_configurations(&self, cx: &App) -> Result<Vec<RunConfig>, String> {
        self.run_file_text(cx)?.map_or_else(
            || Ok(Vec::new()),
            |text| RunFile::parse(&text).map(|f| f.configurations),
        )
    }

    /// run.json's text as it is read (an open document's, unsaved edits
    /// and all); `None` for no file.
    fn run_file_text(&self, cx: &App) -> Result<Option<String>, String> {
        let path = self.run_file_path();
        match self.open_text(&path, cx) {
            Some(text) => Ok(Some(text)),
            None => match std::fs::read_to_string(&path) {
                Ok(text) => Ok(Some(text)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.to_string()),
            },
        }
    }

    /// An offered row edited (the C# and F# pack's rung 2, Rider's generated
    /// rows as behaviour): it is written into `.weep/run.json` after the
    /// file's rows, through the open document when there is one. Its line
    /// there, once written.
    fn write_offered_run(&mut self, config: &RunConfig, cx: &mut Context<Self>) -> Option<usize> {
        let file = self.run_file();
        let text = match self.run_file_text(cx) {
            Ok(text) => text.unwrap_or_else(|| weep_run::config::TEMPLATE.to_string()),
            Err(e) => {
                self.notify_error("run.json could not be read", e, cx);
                return None;
            }
        };
        let mut run_file = match RunFile::parse(&text) {
            Ok(f) => f,
            Err(e) => {
                self.notify_error("run.json could not be read", e, cx);
                return None;
            }
        };
        run_file.configurations.push(config.clone());
        let new_text = run_file.to_text();
        let open = self
            .documents
            .iter()
            .find(|d| d.read(cx).path.as_deref() == Some(file.write.as_path()))
            .cloned();
        match open {
            Some(doc) => doc.update(cx, |d, cx| d.edit(cx, |b| b.set_text(&new_text))),
            None => {
                if let Err(e) = file.write(&new_text) {
                    self.notify_error("Cannot write run.json", e.to_string(), cx);
                    return None;
                }
                self.files_changed(cx);
            }
        }
        RunFile::parse(&new_text)
            .ok()?
            .configurations
            .last()
            .and_then(|c| c.line)
    }

    pub(super) fn run_configurations_or_notify(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<RunConfig> {
        match self.run_configurations(cx) {
            Ok(configs) => configs,
            Err(e) => {
                self.notify_error("run.json could not be read", e, cx);
                Vec::new()
            }
        }
    }

    pub(super) fn run_view(&self, id: usize) -> Option<&Entity<RunView>> {
        self.runs
            .iter()
            .find(|(rid, _)| *rid == id)
            .map(|(_, view)| view)
    }

    /// The recent runs as indices into `configs`, most recent first.
    fn recent_run_indices(&self, configs: &[RunConfig], cx: &App) -> Vec<usize> {
        let limit = Self::settings(cx).run_recent_configurations_size();
        self.recent_runs
            .iter()
            .filter_map(|name| configs.iter().position(|c| &c.name == name))
            .take(limit)
            .collect()
    }

    pub(super) fn remember_run(&mut self, name: &str) {
        self.recent_runs.retain(|n| n != name);
        self.recent_runs.insert(0, name.to_string());
        self.recent_runs.truncate(20);
        self.run_icons.last_run = None;
        self.save_layout();
    }

    /// Runs a row of run.json, and remembers it.
    pub(super) fn run_config(&mut self, config: &RunConfig, cx: &mut Context<Self>) {
        if self.launch_config(config, cx) {
            self.remember_run(&config.name);
        }
    }

    /// Runs a configuration, its dependencies first (`dependsOn`), in a run
    /// tab ([`start_tab`]). Whether it started or waits on the "Stop and
    /// Rerun" question; a notification says why not.
    pub(super) fn launch_config(&mut self, config: &RunConfig, cx: &mut Context<Self>) -> bool {
        // A toolchain gone from the disk is found again first.
        self.toolchains_before_start(cx);
        // M9: a test configuration the Tests tool runs itself (the tests
        // lane), after its dependencies (in a run tab, through the chain's
        // gate) when it has any.
        if self.is_test_config(config, cx) {
            if !config.depends_on.is_empty() {
                return self.launch_chain(config, Some(Then::Tests), cx);
            }
            if self.run_as_tests(config, cx) {
                return true;
            }
        }
        self.launch_chain(config, None, cx)
    }

    /// The command of a configuration, `run.environmentFile` read.
    pub(super) fn config_command(&self, config: &RunConfig, cx: &App) -> Result<Command, String> {
        let env_file = Self::settings(cx)
            .run_environment_file()
            .map(|f| self.root.join(f));
        let mut command = config.command(&self.root, env_file.as_deref())?;
        // The Python pack: Fleet's `python.extraPaths` on `PYTHONPATH` for
        // a Python row's run (the test runner puts its reporters before).
        if weep_run::python::is_row(&config.kind) {
            let extra = extra_python_paths(&self.root, &Self::settings(cx).python_extra_paths());
            weep_run::python::add_python_path(&mut command, &extra);
        }
        // The C# and F# pack's rung 5: Fleet's `dotnet.build.*` keys on a
        // build row.
        if config.kind == weep_run::dotnet::BUILD {
            Self::dotnet_build_settings(&mut command, cx);
        }
        // The HTTP client: the workspace's chosen environment and the
        // user's own `weep.http.*` keys on a `weep.http` row's call.
        if weep_run::http::is_row(&config.kind) {
            weep_run::http::apply(&mut command, &self.http_start(cx));
        }
        // Docker: the program the user's own settings name.
        let docker = Self::settings(cx).docker_executable_path();
        weep_run::docker::apply(&config.kind, &mut command, docker);
        Ok(command)
    }

    /// What a start of `config` runs, in order: its dependencies from
    /// run.json as it is now (the open document's text counts), then
    /// itself. A row without any is itself alone, as a source file's run
    /// icon is (its configuration is in no file).
    fn plan_chain(&self, config: &RunConfig, cx: &App) -> Result<Vec<RunConfig>, String> {
        if config.depends_on.is_empty() {
            return Ok(vec![config.clone()]);
        }
        let mut configs = self.run_configurations(cx)?;
        // The row as the file has it, else (edited meanwhile) by name, else
        // on its own after the file's rows.
        // (one with arguments or an answer given at its start stays as it
        // is: the file's own would ask again).
        let asks = |c: &RunConfig| crate::pack::run_asks(c, &self.root).is_some();
        let target = configs
            .iter()
            .position(|c| c == config)
            .or_else(|| {
                configs
                    .iter()
                    .position(|c| c.name == config.name && !asks(c))
            })
            .unwrap_or_else(|| {
                configs.push(config.clone());
                configs.len() - 1
            });
        let order = weep_run::run_order(&configs, target).map_err(|e| e.to_string())?;
        Ok(order.into_iter().map(|ix| configs[ix].clone()).collect())
    }

    /// The steps of `chain`, every command resolved before the first starts.
    fn chain_steps(&self, chain: &[RunConfig], cx: &App) -> Result<Vec<RunStep>, String> {
        chain
            .iter()
            .map(|c| {
                self.config_command(c, cx).map(|command| RunStep {
                    name: c.name.clone(),
                    kind: c.kind.clone(),
                    command,
                })
            })
            .collect()
    }

    /// What every start and every rerun of `config` goes through before
    /// anything runs: its toolchain found again, its refusal to be
    /// debugged, its chain ordered from run.json as it is now, every
    /// command resolved with the settings and the choices as they are now,
    /// and the request files the chain sends from written. The chain (less
    /// `config` where `then` starts it) and its steps.
    fn prepare_run(
        &mut self,
        config: &RunConfig,
        then: Option<Then>,
        cx: &mut Context<Self>,
    ) -> Result<(Vec<RunConfig>, Vec<RunStep>), String> {
        self.toolchains_before_start(cx);
        if then == Some(Then::Debug) {
            if let Some(refusal) = self.debug_refusal(config, cx) {
                return Err(refusal);
            }
        }
        let mut chain = self.plan_chain(config, cx)?;
        if then.is_some() {
            chain.pop();
        }
        let steps = self.chain_steps(&chain, cx)?;
        // The HTTP client: the launcher reads the files.
        self.http_save_request_files(&steps, cx)?;
        Ok((chain, steps))
    }

    /// Starts `config` after its dependencies; debugs it or runs its
    /// tests after them when `then` says (its own refusals checked first).
    /// Whether it started or waits on what it asks first
    /// (`pack::run_asks`).
    pub(super) fn launch_chain(
        &mut self,
        config: &RunConfig,
        then: Option<Then>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(ask) = crate::pack::run_asks(config, &self.root) else {
            return self.launch_answered(config, config, then, cx);
        };
        let kept = config.clone();
        self.ask_run(ask, config, cx, move |this, config, cx| {
            this.launch_answered(&kept, &config, then, cx);
        });
        true
    }

    /// Asks what a start of `config` must know: its arguments in the
    /// prompt, which starts the row they make; whether to run it in
    /// Fleet's confirm dialog, `yes` then given the row with the answer.
    fn ask_run(
        &mut self,
        ask: crate::pack::RunAsk,
        config: &RunConfig,
        cx: &mut Context<Self>,
        yes: impl FnOnce(&mut Self, RunConfig, &mut Context<Self>) + 'static,
    ) {
        match ask {
            crate::pack::RunAsk::Arguments { hint, needs } => {
                let kind = PromptKind::RunArguments {
                    config: Box::new(config.clone()),
                    hint: hint.into(),
                    needs: needs.into(),
                };
                self.prompt_later(None, kind, Vec::new(), cx);
            }
            crate::pack::RunAsk::Confirm { title, message } => {
                let answered = crate::pack::run_confirmed(config);
                self.confirm(
                    title,
                    message.map(Into::into),
                    vec![
                        DialogButton::primary("Run"),
                        DialogButton::secondary("Cancel"),
                    ],
                    cx,
                    move |this, choice, cx| {
                        if choice == 0 {
                            yes(this, answered, cx);
                        }
                    },
                );
                // Enter cancels: its author wants it asked.
                if let Some(dialog) = self.dialog.clone() {
                    dialog.update(cx, |dialog, cx| dialog.focus_button(1, cx));
                }
            }
        }
    }

    /// Starts `config`, `kept` with what it asks answered: a rerun of the
    /// tab asks again.
    fn launch_answered(
        &mut self,
        kept: &RunConfig,
        config: &RunConfig,
        then: Option<Then>,
        cx: &mut Context<Self>,
    ) -> bool {
        let debug = then == Some(Then::Debug);
        let (chain, steps) = match self.prepare_run(config, then, cx) {
            Ok(prepared) => prepared,
            Err(e) => {
                self.notify_error(cannot(then), e, cx);
                return false;
            }
        };
        // A request is prepared again too: its file, the chosen
        // environment and the settings may be others by then.
        let again =
            !config.depends_on.is_empty() || weep_run::http::is_row(&config.kind) || kept != config;
        let replan = again.then(|| (kept.clone(), then));
        let then = then.map(|t| (config.clone(), t));
        let parallel: Vec<(&str, bool)> = chain
            .iter()
            .map(|c| (c.name.as_str(), c.allow_parallel_run))
            .collect();
        let target = (!debug).then_some((config.name.as_str(), config.allow_parallel_run));
        let place = self.start_tab_for(&parallel, target, cx);
        self.start_steps(place, steps, replan, then, cx);
        true
    }

    /// [`start_tab`] on the run tabs as they are.
    fn start_tab_for(
        &self,
        chain: &[(&str, bool)],
        target: Option<(&str, bool)>,
        cx: &App,
    ) -> StartTab {
        let tabs: Vec<TabNow> = self
            .runs
            .iter()
            .map(|(id, v)| {
                let v = v.read(cx);
                TabNow {
                    id: *id,
                    running: v.running(cx).then(|| v.name().to_string()),
                    start_name: v.start_name().to_string(),
                }
            })
            .collect();
        start_tab(&tabs, chain, target)
    }

    /// Runs `steps` where `place` says, after Fleet's question when it asks.
    fn start_steps(
        &mut self,
        place: StartTab,
        steps: Vec<RunStep>,
        replan: Option<(RunConfig, Option<Then>)>,
        then: Option<(RunConfig, Then)>,
        cx: &mut Context<Self>,
    ) {
        match place {
            StartTab::Ask { tab, name } => {
                let (title, message) = stop_and_rerun_question(&name);
                self.confirm(
                    title,
                    Some(message.into()),
                    vec![
                        DialogButton::primary("Stop and Rerun"),
                        DialogButton::secondary("Cancel"),
                    ],
                    cx,
                    move |this, choice, cx| {
                        if choice == 0 {
                            this.put_steps(tab, steps, replan, then, cx);
                        }
                    },
                );
            }
            StartTab::Reuse(id) => self.put_steps(id, steps, replan, then, cx),
            StartTab::New => {
                let view = cx.new(|cx| RunView::with_steps(steps, replan, then, cx));
                self.add_run_tab(view, cx);
            }
        }
    }

    /// Runs `steps` in run tab `id` (stopping what it runs), or in a new tab
    /// when it has closed meanwhile.
    fn put_steps(
        &mut self,
        id: usize,
        steps: Vec<RunStep>,
        replan: Option<(RunConfig, Option<Then>)>,
        then: Option<(RunConfig, Then)>,
        cx: &mut Context<Self>,
    ) {
        if self.window_closed || steps.is_empty() {
            return;
        }
        match self.run_view(id).cloned() {
            Some(view) => {
                view.update(cx, |v, cx| v.set_steps(steps, replan, then, cx));
                self.show_run_tab(id, cx);
            }
            None => self.start_steps(StartTab::New, steps, replan, then, cx),
        }
    }

    /// Rerun on a tab a `dependsOn` start or a request made: the row
    /// prepared again as a start is ([`Workspace::prepare_run`]), in the
    /// same tab.
    fn rerun_chain(
        &mut self,
        id: usize,
        config: RunConfig,
        then: Option<Then>,
        cx: &mut Context<Self>,
    ) {
        let Some(ask) = crate::pack::run_asks(&config, &self.root) else {
            return self.rerun_answered(id, config, None, then, cx);
        };
        let kept = config.clone();
        self.ask_run(ask, &config, cx, move |this, answered, cx| {
            this.rerun_answered(id, kept, Some(answered), then, cx)
        });
    }

    fn rerun_answered(
        &mut self,
        id: usize,
        config: RunConfig,
        answered: Option<RunConfig>,
        then: Option<Then>,
        cx: &mut Context<Self>,
    ) {
        let prepared = self.http_row_now(&config, cx).and_then(|config| {
            let run = answered.as_ref().unwrap_or(&config);
            let (_, steps) = self.prepare_run(run, then, cx)?;
            Ok((self.http_started(config, cx), steps))
        });
        match prepared {
            Ok((config, steps)) => {
                let after = then.map(|t| (config.clone(), t));
                self.put_steps(id, steps, Some((config, then)), after, cx);
            }
            Err(e) => self.notify_error(cannot(then), e, cx),
        }
    }

    /// Steps of their own (EF Core's build and command, the C# and F#
    /// pack's rung 6): a new run tab, named by the last step.
    pub(super) fn start_run_steps(&mut self, steps: Vec<RunStep>, cx: &mut Context<Self>) {
        self.start_steps(StartTab::New, steps, None, None, cx);
    }

    /// A typed command line from the popup: a tab of its own.
    fn start_run(&mut self, command: Command, name: String, kind: String, cx: &mut Context<Self>) {
        let step = RunStep {
            name,
            kind,
            command,
        };
        self.start_steps(StartTab::New, vec![step], None, None, cx);
    }

    /// A run tab of this name whose process (or debug session) has ended.
    fn idle_run_tab(&self, name: &str, cx: &App) -> Option<(usize, Entity<RunView>)> {
        self.runs
            .iter()
            .find(|(_, v)| v.read(cx).start_name() == name && !v.read(cx).running(cx))
            .map(|(id, v)| (*id, v.clone()))
    }

    /// M8: a debug session's run tab (batch 13: Fleet shows the build and
    /// the adapter's command line in a bottom-panel tab named after the
    /// configuration), reusing an idle tab of the same name; shown and
    /// focused as a run's is.
    pub(super) fn start_debug_run_tab(
        &mut self,
        session: Entity<DebugSession>,
        name: String,
        kind: String,
        cx: &mut Context<Self>,
    ) {
        if let Some((id, view)) = self.idle_run_tab(&name, cx) {
            view.update(cx, |v, cx| v.set_debug(session, cx));
            self.show_run_tab(id, cx);
            return;
        }
        let view = cx.new(|cx| RunView::for_debug(name, kind, session, cx));
        self.add_run_tab(view, cx);
    }

    /// Its id.
    pub(super) fn add_run_tab(&mut self, view: Entity<RunView>, cx: &mut Context<Self>) -> usize {
        let id = self.next_run;
        self.next_run += 1;
        cx.subscribe(
            &view,
            move |this, view, event: &RunViewEvent, cx| match event {
                RunViewEvent::Exited(code) => {
                    // M12: a build's messages for the Problems tool.
                    this.problems_from_run(&view, cx);
                    // C and C++: a CMake row's configure leaves the reply
                    // its targets are read from.
                    let kind = view.read(cx).step_kind().map(str::to_string);
                    // A build tool's install: what it leaves is read again.
                    let installed = this.reads_projects_after_run(view.read(cx).name());
                    if installed || kind.is_some_and(|k| crate::pack::reads_projects_after(&k)) {
                        this.build_projects_read_again(cx);
                    }
                    // The Java and Kotlin pack: a reload's or a download's
                    // end is told to the server that imports the project.
                    if installed {
                        this.import_projects_again(cx);
                    }
                    // The C# and F# pack: a server that loaded a project
                    // without its packages does not see them come.
                    let restoring = view
                        .read(cx)
                        .step_command()
                        .filter(|c| weep_run::dotnet::restores(&c.program, &c.args))
                        .filter(|_| *code == Some(0))
                        .cloned();
                    if let Some(command) = restoring {
                        this.servers_after_restore(&command, cx);
                    }
                    cx.notify()
                }
                RunViewEvent::DebugRestart(session) => {
                    this.restart_debug_session(session.clone(), cx)
                }
                // M9: the cargo lane's (`workspace/cargo.rs`).
                RunViewEvent::ApplyFix(request) => this.apply_compiler_fix(request.clone(), cx),
                RunViewEvent::RerunJob => this.coverage_again(cx),
                RunViewEvent::Rerun { config, then } => {
                    this.rerun_chain(id, config.clone(), *then, cx)
                }
                // Nothing starts for a closed window.
                RunViewEvent::DependenciesDone(_, _) if this.window_closed => {}
                RunViewEvent::DependenciesDone(config, Then::Debug) => {
                    this.launch_debug(config, cx);
                }
                RunViewEvent::DependenciesDone(config, Then::Tests) => {
                    // A test plan that cannot be made runs as a plain row.
                    if !this.run_as_tests(config, cx) {
                        let alone = RunConfig {
                            depends_on: Vec::new(),
                            ..config.clone()
                        };
                        this.launch_chain(&alone, None, cx);
                    }
                }
                RunViewEvent::OpenLink(target) => this.open_link(target.clone(), cx),
                // The C# and F# pack: a .NET run that wanted a restore.
                // Rung 5: with the Restore offer where it names what to
                // restore.
                RunViewEvent::Said(text) => {
                    this.notify_restorable(Level::Info, "The run failed", text.clone(), cx)
                }
                // What a step that ended offered was clicked: a request's
                // response opened as a document (`workspace/http.rs`).
                RunViewEvent::Offered => this.http_open_response(&view, cx),
            },
        )
        .detach();
        let root = self.root.clone();
        // The C# and F# pack's rung 6: a stack frame's place a link where
        // its language is present.
        let forms = self.present.link_forms();
        view.update(cx, |v, _| {
            v.set_link_root(root);
            v.set_link_forms(forms);
        });
        self.runs.push((id, view));
        let panel = self.panel_mut(Side::Bottom);
        panel.tools.push(ToolTab {
            tool: Tool::Run,
            instance: id,
        });
        panel.active = panel.tools.len() - 1;
        panel.open = true;
        self.show_run_tab(id, cx);
        id
    }

    /// Shows run tab `id` in the bottom panel and gives it the focus (batch
    /// 11: the tab turns blue as the run starts).
    pub(super) fn show_run_tab(&mut self, id: usize, cx: &mut Context<Self>) {
        // The run's tab may have been dragged: among the editor's tabs it
        // is shown there, in another panel or half there.
        let this = |t: &ToolTab| t.tool == Tool::Run && t.instance == id;
        if let Some((p, ix)) = self.hosted_tool(this) {
            self.panes[p].active = Some(ix);
            // Its split takes the focus, as its panel would.
            self.active_pane = p;
            if let Some(view) = self.run_view(id) {
                let handle = view.read(cx).focus_handle(cx);
                self.focus_later(handle, cx);
            }
        }
        let side = Side::ALL
            .into_iter()
            .find(|s| self.panel(*s).all_tools().any(this))
            .unwrap_or(Side::Bottom);
        let panel = self.panel_mut(side);
        if let Some(ix) = panel.seek(this) {
            panel.active = ix;
            panel.open = true;
            if let Some(view) = self.run_view(id) {
                let handle = view.read(cx).focus_handle(cx);
                self.focus_later(handle, cx);
            }
        }
        self.save_layout();
        cx.notify();
    }

    /// The run tab the bottom panel shows, when it is one.
    pub(super) fn active_run(&self, cx: &App) -> Option<Entity<RunView>> {
        let panel = self.panel(Side::Bottom);
        let tab = panel.tools.get(panel.active)?;
        if tab.tool != Tool::Run {
            return None;
        }
        let _ = cx;
        self.run_view(tab.instance).cloned()
    }

    /// A gutter run icon was clicked: configuration `ix` of run.json.
    pub(super) fn run_configuration_at(&mut self, ix: usize, cx: &mut Context<Self>) {
        let configs = self.run_configurations_or_notify(cx);
        if let Some(config) = configs.get(ix).cloned() {
            self.run_config(&config, cx);
        }
    }

    /// Runs or debugs what a gutter run icon stands for.
    fn start_icon(&mut self, target: &IconTarget, row: GutterRunRow, cx: &mut Context<Self>) {
        match (target, row) {
            (IconTarget::Row(ix), GutterRunRow::Run) => self.run_configuration_at(*ix, cx),
            (IconTarget::Row(ix), GutterRunRow::Debug) => self.debug_configuration_at(*ix, cx),
            (IconTarget::Source(g), GutterRunRow::Run) => self.run_generated(g.config.clone(), cx),
            (IconTarget::Source(g), GutterRunRow::Debug) => self.debug_generated(*g.clone(), cx),
        }
    }

    /// M8: a left click on gutter run icon `ix` (twenty-fourth pass), a
    /// source file's or run.json's: Shift runs its configuration, Alt debugs
    /// it where WEEP can, a plain click opens the icon's menu at `anchor`
    /// (`run_popup::gutter_click`).
    pub(super) fn run_icon_click(
        &mut self,
        editor: &Entity<EditorView>,
        ix: usize,
        anchor: Point<Pixels>,
        shift: bool,
        alt: bool,
        cx: &mut Context<Self>,
    ) {
        // A SQL file's statement (`workspace/console.rs`).
        if self.run_statement_icon(editor, ix, cx) {
            return;
        }
        let source = editor.read(cx).document.read(cx).run_icon(ix).cloned();
        let (target, name, debug) = match source {
            Some(g) => {
                let (name, debug) = (g.config.name.clone(), g.debug);
                (IconTarget::Source(Box::new(g)), name, debug)
            }
            None => {
                // The rows are the read run.json's: a `.fleet/run.json`
                // that `.weep`'s shadows, or another folder's, runs nothing.
                if editor.read(cx).path(cx) != Some(self.run_file_path()) {
                    return;
                }
                let configs = self.run_configurations_or_notify(cx);
                let Some(config) = configs.get(ix) else {
                    return;
                };
                let debug = crate::run_popup::debuggable(&config.kind);
                (IconTarget::Row(ix), config.name.clone(), debug)
            }
        };
        match crate::run_popup::gutter_click(shift, alt, debug) {
            GutterClick::Run => self.start_icon(&target, GutterRunRow::Run, cx),
            GutterClick::Debug => self.start_icon(&target, GutterRunRow::Debug, cx),
            GutterClick::Menu => self.run_icon_menu(editor, target, &name, debug, anchor, cx),
        }
    }

    /// The run icon's menu: "Run 'name'" and, where WEEP can debug the row,
    /// "Debug 'name'", each with its green icon and its in-context chord,
    /// then Fleet's hint line; Debug starts the session as the popup's
    /// Debug does.
    fn run_icon_menu(
        &mut self,
        editor: &Entity<EditorView>,
        target: IconTarget,
        name: &str,
        debug: bool,
        anchor: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let entity = cx.entity();
        let green = cx.global::<Theme>().icon_green;
        let mut entries: Vec<MenuEntry> = crate::run_popup::gutter_run_rows(debug)
            .into_iter()
            .map(|row| {
                let entity = entity.clone();
                let target = target.clone();
                let mut entry = MenuEntry::custom(row.label(name), move |_, cx| {
                    entity.update(cx, |this, cx| this.start_icon(&target, row, cx));
                });
                if let MenuEntry::Item(item) = &mut entry {
                    item.shortcut = crate::keymap::hint_for(cx, row.chord_action()).map(Into::into);
                    let (path, glyph) = row.icon();
                    item.icon = Some(MenuIcon {
                        path: path.into(),
                        color: green,
                        glyph,
                    });
                }
                entry
            })
            .collect();
        entries.push(MenuEntry::Hint(
            crate::run_popup::gutter_run_hint(debug, weep_keymap::Platform::current()).into(),
        ));
        let focus = editor.read(cx).focus_handle(cx);
        self.open_menu(entries, anchor, Some(focus), cx);
    }

    // ---- actions -----------------------------------------------------------------

    /// `run-and-debug` (Ctrl+R): the Run & Debug popup.
    pub(super) fn run_and_debug(
        &mut self,
        _: &RunAndDebug,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_run_popup(window, cx);
    }

    pub(super) fn open_run_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.instead_of_menu(window, cx, Self::open_run_popup) {
            return;
        }
        if let Some(popup) = self.run_popup.clone() {
            popup.read(cx).focus_handle(cx).focus(window, cx);
            return;
        }
        // The configuration at run.json's caret first (batch 13: Fleet
        // listed "debug fixture" first with the caret on it).
        let context = self.run_configuration_at_caret(cx);
        let configs = self.run_configurations_or_notify(cx);
        let recent = self.recent_run_indices(&configs, cx);
        let name = self
            .root
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let popup = cx.new(|cx| RunPopup::new(configs, recent, context, name, cx));
        cx.subscribe_in(&popup, window, Self::on_run_popup_event)
            .detach();
        popup.read(cx).focus_handle(cx).focus(window, cx);
        self.run_popup = Some(popup);
        cx.notify();
    }

    fn close_run_popup(&mut self, cx: &mut Context<Self>) {
        if let Some(popup) = self.run_popup.take() {
            let closed = popup.read(cx).focus_handle(cx);
            self.focus_after(closed, cx);
        }
        cx.notify();
    }

    fn on_run_popup_event(
        &mut self,
        popup: &Entity<RunPopup>,
        event: &RunPopupEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.run_popup.as_ref() != Some(popup) {
            return;
        }
        match event {
            RunPopupEvent::Run(ix) => {
                self.close_run_popup(cx);
                self.run_configuration_at(*ix, cx);
            }
            RunPopupEvent::Debug(ix) => {
                self.close_run_popup(cx);
                self.debug_configuration_at(*ix, cx);
            }
            RunPopupEvent::Command(text) => {
                self.close_run_popup(cx);
                let command = Command::shell(text, &self.root);
                self.start_run(command, text.clone(), "shell".into(), cx);
            }
            RunPopupEvent::Edit(ix) => {
                self.close_run_popup(cx);
                self.edit_run_configurations(*ix, cx);
            }
            RunPopupEvent::Delete(ix) => {
                self.delete_run_configuration(*ix, cx);
                let configs = self.run_configurations_or_notify(cx);
                let recent = self.recent_run_indices(&configs, cx);
                popup.update(cx, |p, cx| p.set_configs(configs, recent, cx));
            }
            RunPopupEvent::More(ix, at) => {
                let ix = *ix;
                let entity = cx.entity();
                let edit_entity = entity.clone();
                let entries = vec![
                    MenuEntry::custom("Edit Configuration", move |_, cx| {
                        edit_entity.update(cx, |this, cx| {
                            this.close_run_popup(cx);
                            this.edit_run_configurations(Some(ix), cx);
                        });
                    }),
                    MenuEntry::custom("Delete Configuration", move |_, cx| {
                        entity.update(cx, |this, cx| {
                            this.delete_run_configuration(ix, cx);
                            if let Some(popup) = this.run_popup.clone() {
                                let configs = this.run_configurations_or_notify(cx);
                                let recent = this.recent_run_indices(&configs, cx);
                                popup.update(cx, |p, cx| p.set_configs(configs, recent, cx));
                            }
                        });
                    }),
                ];
                let focus = popup.read(cx).focus_handle(cx);
                self.open_menu(entries, *at, Some(focus), cx);
            }
            RunPopupEvent::Cancel => self.close_run_popup(cx),
        }
    }

    /// "Edit Run Configurations...": `.weep/run.json` in a tab, the file
    /// WEEP writes, never Fleet's: where only `.fleet/run.json` is, its text
    /// (an open tab's, unsaved edits and all) is copied to `.weep` first and
    /// shadows it from then on; with neither, written with Fleet's template.
    /// The caret on a configuration's line when one is named.
    pub(super) fn edit_run_configurations(&mut self, ix: Option<usize>, cx: &mut Context<Self>) {
        // An offered row is written into the file first, then shown there.
        let offered = ix
            .and_then(|ix| self.run_configurations(cx).ok()?.into_iter().nth(ix))
            .filter(|c| c.line.is_none());
        if let Some(config) = offered {
            let Some(line) = self.write_offered_run(&config, cx) else {
                return;
            };
            let path = self.run_file().write.clone();
            self.show_run_line(&path, Some(line), cx);
            return;
        }
        let file = self.run_file();
        let path = file.write.clone();
        if !path.exists() {
            let read = file.read();
            let text = match self.open_text(&read, cx) {
                Some(text) => Ok(text),
                None if read != path => std::fs::read_to_string(&read),
                None => Ok(weep_run::config::TEMPLATE.to_string()),
            };
            if let Err(e) = text.and_then(|text| file.write(&text)) {
                self.notify_error("Cannot create run.json", e.to_string(), cx);
                return;
            }
            self.files_changed(cx);
        }
        let line = ix.and_then(|ix| self.run_configurations(cx).ok()?.get(ix)?.line);
        self.show_run_line(&path, line, cx);
    }

    /// Opens the run file, its editor taking the focus, the caret on `line`.
    fn show_run_line(&mut self, path: &Path, line: Option<usize>, cx: &mut Context<Self>) {
        let place = |e: &mut EditorView, cx: &mut Context<EditorView>| {
            if let Some(line) = line {
                e.goto(line, 0, cx);
            }
        };
        if let Some(handle) = self.open_at(path, cx, place) {
            self.focus_later(handle, cx);
        }
    }

    pub(super) fn run_edit_configurations(
        &mut self,
        _: &RunEditConfigurations,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_run_configurations(None, cx);
    }

    /// `run/delete-configuration`: the row goes from run.json, through the
    /// open document when there is one (one undo step), else on disk. One
    /// read from Fleet's `.fleet/run.json` is written to `.weep/run.json`
    /// instead, which shadows it from then on.
    fn delete_run_configuration(&mut self, ix: usize, cx: &mut Context<Self>) {
        let file = self.run_file();
        let path = file.read();
        let open = self
            .documents
            .iter()
            .find(|d| d.read(cx).path.as_deref() == Some(path.as_path()))
            .cloned();
        let text = match &open {
            Some(doc) => doc.read(cx).buffer.text(),
            None => match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => {
                    self.notify_error("run.json could not be read", e.to_string(), cx);
                    return;
                }
            },
        };
        let run_file = match RunFile::parse(&text) {
            Ok(f) => f,
            Err(e) => {
                self.notify_error("run.json could not be read", e, cx);
                return;
            }
        };
        if ix >= run_file.configurations.len() {
            return;
        }
        let new_text = run_file.without(ix).to_text();
        match open {
            Some(doc) if path == file.write => {
                doc.update(cx, |d, cx| d.edit(cx, |b| b.set_text(&new_text)))
            }
            _ => match file.write(&new_text) {
                Ok(()) if path != file.write => self.files_changed(cx),
                Ok(()) => {}
                Err(e) => self.notify_error("Cannot write run.json", e.to_string(), cx),
            },
        }
    }

    /// `run/run-in-context` (Ctrl+Shift+R): in run.json the configuration at
    /// the caret, on a source file's run icon row what the icon runs;
    /// elsewhere the last run again; with nothing to run, the popup.
    pub(super) fn run_in_context(
        &mut self,
        _: &RunInContext,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.run_configuration_at_caret(cx) {
            let configs = self.run_configurations_or_notify(cx);
            if let Some(config) = configs.get(ix).cloned() {
                self.run_config(&config, cx);
                return;
            }
        }
        // In a request file, the request the caret is in.
        let at_caret = self
            .run_icon_at_caret(cx)
            .map(|g| g.config)
            .or_else(|| self.http_request_at_caret(cx));
        if let Some(config) = at_caret.or_else(|| self.run_icons.last_run.clone()) {
            self.run_generated(config, cx);
            return;
        }
        if let Some(name) = self.recent_runs.first().cloned() {
            let configs = self.run_configurations_or_notify(cx);
            if let Some(config) = configs.into_iter().find(|c| c.name == name) {
                self.run_config(&config, cx);
                return;
            }
        }
        self.open_run_popup(window, cx);
    }

    /// With run.json in the active editor, the configuration the caret is
    /// in (the last one starting at or above its row; the first when the
    /// caret is above them all). `run/run-in-context` and
    /// `debug/debug-in-context` share it.
    pub(super) fn run_configuration_at_caret(&mut self, cx: &mut Context<Self>) -> Option<usize> {
        let run_path = self.run_file_path();
        let editor = self.active_editor()?.clone();
        if editor.read(cx).path(cx) != Some(run_path) {
            return None;
        }
        let row = editor.update(cx, |e, cx| {
            let head = e.cursor.selection.head;
            e.document.read(cx).buffer.offset_to_point(head).row
        });
        let configs = self.run_configurations_or_notify(cx);
        configs
            .iter()
            .rposition(|c| c.line.is_some_and(|l| l <= row))
            .or(if configs.is_empty() { None } else { Some(0) })
    }

    /// Whether a tool tab is on screen: the front one of an open panel's
    /// half, or of a split.
    pub(super) fn in_front(&self, this: impl Fn(&ToolTab) -> bool) -> bool {
        let front = |h: &Half| h.tools.get(h.active).is_some_and(&this);
        self.panels
            .iter()
            .any(|p| p.open && p.halves.iter().any(front))
            || self
                .hosted_tool(&this)
                .is_some_and(|(p, ix)| self.panes[p].active == Some(ix))
    }

    /// Every run there is, for `run/rerun` and `run/stop`.
    fn runs_now(&self, window: &Window, cx: &App) -> Vec<RunNow> {
        let mut runs: Vec<RunNow> = self
            .runs
            .iter()
            .map(|(id, view)| {
                let v = view.read(cx);
                RunNow {
                    id: RunId::Tab(*id),
                    started: v.started(),
                    running: v.running(cx),
                    focused: v.focus_handle(cx).contains_focused(window, cx),
                    shown: self.in_front(|t| t.tool == Tool::Run && t.instance == *id),
                }
            })
            .collect();
        let tests = self.rust_tools.tests.read(cx);
        if tests.can_rerun() {
            runs.push(RunNow {
                id: RunId::Tests,
                started: tests.started(),
                running: tests.running(),
                focused: tests.focus_handle(cx).contains_focused(window, cx),
                shown: self.in_front(|t| t.tool == Tool::Tests),
            });
        }
        runs
    }

    /// `run/rerun` (Ctrl+Alt+R): the run at hand or the last one again, in
    /// its own place ([`to_rerun`]; batch 11: the shown tab's).
    pub(super) fn rerun(&mut self, _: &Rerun, window: &mut Window, cx: &mut Context<Self>) {
        match to_rerun(&self.runs_now(window, cx)) {
            Some(RunId::Tests) => {
                let tests = self.rust_tools.tests.clone();
                tests.update(cx, |t, cx| t.rerun(cx));
                // Without the focus, as any start of tests.
                self.reveal_tests_tool(cx);
            }
            Some(RunId::Tab(id)) => {
                if let Some(view) = self.run_view(id).cloned() {
                    let at_hand = self.active_run(cx).as_ref() == Some(&view)
                        || view.focus_handle(cx).contains_focused(window, cx);
                    view.update(cx, |v, cx| v.restart(cx));
                    if !at_hand {
                        self.show_run_tab(id, cx);
                    }
                    cx.notify();
                }
            }
            None => self.run_in_context(&RunInContext, window, cx),
        }
    }

    /// `stop-run-configurations`: every running process.
    pub(super) fn stop_run_configurations(
        &mut self,
        _: &StopRunConfigurations,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for (_, view) in &self.runs {
            view.update(cx, |v, cx| v.stop(cx));
        }
        // M9: a test run is a running configuration too.
        self.rust_tools.tests.update(cx, |t, cx| t.stop(cx));
        cx.notify();
    }

    /// `run/stop`: the run at hand, else the last one still running
    /// ([`to_stop`]).
    pub(super) fn run_stop(&mut self, _: &RunStop, window: &mut Window, cx: &mut Context<Self>) {
        match to_stop(&self.runs_now(window, cx)) {
            Some(RunId::Tests) => {
                let tests = self.rust_tools.tests.clone();
                tests.update(cx, |t, cx| t.stop(cx));
            }
            Some(RunId::Tab(id)) => {
                if let Some(view) = self.run_view(id).cloned() {
                    view.update(cx, |v, cx| v.stop(cx));
                    cx.notify();
                }
            }
            None => {}
        }
    }

    /// Closing a run tab stops its process.
    pub(super) fn drop_run(&mut self, id: usize, cx: &mut Context<Self>) {
        if let Some(view) = self.run_view(id).cloned() {
            view.update(cx, |v, cx| v.stop(cx));
        }
        self.runs.retain(|(rid, _)| *rid != id);
    }
}

/// Fleet's `python.extraPaths` as folders: a relative one is the
/// workspace's, `$PROJECT_DIR$` and the like expanded as a row's are.
pub(crate) fn extra_python_paths(
    root: &std::path::Path,
    paths: &[String],
) -> Vec<std::path::PathBuf> {
    let home = weep_toolchain::home();
    paths
        .iter()
        .map(|p| weep_run::config::expand_variables(p, root, home.as_deref()))
        .map(|p| root.join(p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now(id: RunId, started: u64, state: &str) -> RunNow {
        RunNow {
            id,
            started,
            running: state.contains("running"),
            focused: state.contains("focused"),
            shown: state.contains("shown"),
        }
    }

    /// Run tabs, debug sessions (run tabs too), coverage runs and the Tests
    /// tool's run, mixed.
    #[test]
    fn rerun_goes_to_the_run_at_hand_then_to_the_last_started() {
        use RunId::*;
        // Nothing ran.
        assert_eq!(to_rerun(&[]), None);
        // Neither on screen: the last started, whichever kind it is, not
        // the last opened tab.
        let runs = [now(Tab(1), 5, ""), now(Tab(2), 3, ""), now(Tests, 4, "")];
        assert_eq!(to_rerun(&runs), Some(Tab(1)));
        let runs = [now(Tab(1), 1, "running"), now(Tests, 2, "")];
        assert_eq!(to_rerun(&runs), Some(Tests));
        // On screen: that one, though another started later.
        let runs = [now(Tab(1), 1, "shown"), now(Tests, 2, "")];
        assert_eq!(to_rerun(&runs), Some(Tab(1)));
        let runs = [now(Tab(1), 2, ""), now(Tests, 1, "shown")];
        assert_eq!(to_rerun(&runs), Some(Tests));
        // Both on screen: the later started.
        let runs = [now(Tab(1), 1, "shown"), now(Tests, 2, "shown")];
        assert_eq!(to_rerun(&runs), Some(Tests));
        // The keyboard comes before both.
        let runs = [now(Tab(1), 1, "shown focused"), now(Tests, 2, "shown")];
        assert_eq!(to_rerun(&runs), Some(Tab(1)));
    }

    #[test]
    fn stop_goes_to_what_runs_at_hand_and_never_past_an_ended_one() {
        use RunId::*;
        // The run on screen that still runs, not the ended one beside it.
        let runs = [now(Tab(1), 2, "shown"), now(Tests, 1, "shown running")];
        assert_eq!(to_stop(&runs), Some(Tests));
        let runs = [
            now(Tab(1), 1, "shown focused"),
            now(Tests, 2, "shown running"),
        ];
        assert_eq!(to_stop(&runs), Some(Tests));
        // The keyboard before the later started.
        let runs = [
            now(Tab(1), 1, "shown focused running"),
            now(Tests, 2, "shown running"),
        ];
        assert_eq!(to_stop(&runs), Some(Tab(1)));
        // None on screen: the last started of those running.
        let runs = [
            now(Tab(1), 1, "running"),
            now(Tests, 2, "running"),
            now(Tab(2), 3, ""),
        ];
        assert_eq!(to_stop(&runs), Some(Tests));
        // An ended one on screen: the hidden server goes on.
        let runs = [now(Tab(1), 1, "running"), now(Tests, 2, "shown")];
        assert_eq!(to_stop(&runs), None);
        assert_eq!(to_stop(&[now(Tests, 1, "")]), None);
    }

    fn tab(id: usize, running: Option<&str>, start_name: &str) -> TabNow {
        TabNow {
            id,
            running: running.map(Into::into),
            start_name: start_name.into(),
        }
    }

    /// Fleet 1.48's answers on the probe's run.json.
    #[test]
    fn a_start_asks_reuses_or_opens_a_tab_as_fleet_does() {
        // `client` on `server` while `server` runs: Stop and Rerun 'server',
        // in its tab.
        let tabs = [tab(1, Some("server"), "server")];
        let chain = [("server", false), ("client", false)];
        assert_eq!(
            start_tab(&tabs, &chain, Some(("client", false))),
            StartTab::Ask {
                tab: 1,
                name: "server".into()
            }
        );
        // `server` itself again: the same question.
        assert_eq!(
            start_tab(&tabs, &[("server", false)], Some(("server", false))),
            StartTab::Ask {
                tab: 1,
                name: "server".into()
            }
        );
        // `uses par` while `par` (allowParallelRun) runs: a tab of its own.
        let tabs = [tab(2, Some("par"), "par")];
        let chain = [("par", true), ("uses par", false)];
        assert_eq!(
            start_tab(&tabs, &chain, Some(("uses par", false))),
            StartTab::New
        );
        // A chain tab running its dependency `lint` for `deploy`: starting
        // `deploy` again asks about what runs.
        let tabs = [tab(3, Some("lint"), "deploy")];
        let chain = [("lint", false), ("build", false), ("deploy", false)];
        assert_eq!(
            start_tab(&tabs, &chain, Some(("deploy", false))),
            StartTab::Ask {
                tab: 3,
                name: "lint".into()
            }
        );
        // Finished: the tab of the configuration's name is reused (M6),
        // not for a row that allows parallel runs, nor a debug's
        // dependencies (no target).
        let tabs = [tab(4, None, "build"), tab(5, None, "deploy")];
        assert_eq!(
            start_tab(&tabs, &chain, Some(("deploy", false))),
            StartTab::Reuse(5)
        );
        assert_eq!(
            start_tab(&tabs, &[("deploy", true)], Some(("deploy", true))),
            StartTab::New
        );
        assert_eq!(start_tab(&tabs, &chain[..2], None), StartTab::New);
    }

    #[test]
    fn the_stop_and_rerun_question_in_fleets_words() {
        assert_eq!(
            stop_and_rerun_question("server"),
            (
                "Stop and Rerun \u{2018}server\u{2019}".to_string(),
                "\u{2018}server\u{2019} is not allowed to run in parallel. \
                 Do you want to stop the running one?"
                    .to_string()
            )
        );
    }
}
