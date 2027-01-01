//! The run tool (M6): one tab per started configuration in the bottom panel,
//! as batch 11 caught it: the command line in the secondary colour, the
//! process's output under it in the terminal's mono font (stderr in the
//! terminal's ANSI red, batch 13), and a rerun button at the top right; while
//! the process runs, a stop button joins it on its left in one box (batch
//! 13). The process is `weep_run::Run`; its lines arrive through a channel
//! that wakes this view.
//!
//! M8: a debug session's tab (batch 13: Fleet shows a debugged
//! configuration's build here, under the configuration's name): the
//! session's `output` (the `cargo build` line, the build's text, the
//! adapter's command line, the debuggee's output), each command line after
//! the first opening a block; Stop stops the session, Rerun restarts it.
//!
//! Long lines (batch 13, twenty-first pass): output wraps at the body's
//! width with a hanging indent ([`wrap_hanging`]). The first command line
//! is cut before the buttons, later ones at the body's right padding.
//!
//! M9 (the cargo lane): a `cargo` row that compiles runs with cargo's JSON
//! messages (`weep_cargo::messages::with_json_messages`). The tool shows
//! each diagnostic's rendered text where cargo would have printed it, hides
//! the other JSON lines, and under a diagnostic with a machine-applicable
//! suggestion adds a row "Apply fix: <the help's text>" in the link colour.
//! A click on it (or `weep/run/apply-fix`, the first one not applied) asks
//! the workspace to apply it ([`RunViewEvent::ApplyFix`]); the row then
//! says how that went. The header keeps the command line as configured.
//!
//! A coverage run's tab ([`RunView::run_job`]): the processes are started
//! by the build tool's own code on a thread of its own, through the
//! `weep_run::Worker` handed out; the tab shows each one's command line as
//! a block with its output as it comes, and its Stop ends the job.
//!
//! `dependsOn` (the run-port probe, Fleet 1.48): a tab runs its steps (a
//! configuration's dependencies, then itself) one after another, its title
//! the step running, each step's command line opening a block. A step that
//! exits non-zero, cannot start or is ended by a signal ends the chain
//! there, and so does a stop ([`weep_run::next_step`]; the run-gaps lane:
//! the user's departure from Fleet, which goes on past a failure); a row
//! where the next block would be says which step, how, and what did not
//! run ([`weep_run::halt_note`]), the title and badge staying on that step.
//!
//! Links: the URLs and the paths of existing files in every step's rows
//! (`weep_terminal::links`; relative paths against the folder of the step
//! that printed them, cargo's workspace roots, then the workspace's root)
//! show and open as the terminal's do, in both skins.

use crate::assets::icon;
use crate::debugger::{DebugSession, RunLineKind};
use crate::git_tool::tui_list;
use crate::settings::AppSettings;
use crate::skin::{self, Cell, RowScroll, Skin};
use crate::theme::{Metrics, Theme};
use crate::tooltip::Tooltip;
use futures::channel::mpsc::{unbounded, UnboundedReceiver};
use futures::StreamExt;
use gpui::{
    div, prelude::*, px, App, ClickEvent, Context, ElementId, Entity, EventEmitter, FocusHandle,
    Focusable, Hsla, ModifiersChangedEvent, MouseMoveEvent, Render, ScrollHandle, SharedString,
    Subscription, Task, WeakEntity, Window,
};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use weep_cargo::messages::{self as cargo_messages, Fix, Message as CargoMessage};
use weep_run::{
    halt_note, next_step, watched, Command, Event, Run, RunConfig, StepEnd, Watched, WatchedEvent,
    Worker,
};
use weep_terminal::links::{self, Kind, Link, Resolver, Target};

#[derive(Clone, Debug, PartialEq)]
pub enum RunViewEvent {
    /// The process ended with this code (`None`: a signal).
    Exited(Option<i32>),
    /// M8: Rerun on a debug session's tab: the workspace restarts it.
    DebugRestart(Entity<DebugSession>),
    /// M9: apply a compiler's suggested fix (the workspace edits the files
    /// and answers with [`RunView::fix_done`]).
    ApplyFix(FixRequest),
    /// Rerun on a tab a `dependsOn` start or a request made: the workspace
    /// prepares the configuration again from run.json (Fleet's Rerun ran an edited row's
    /// new command) and hands the steps back through [`RunView::set_steps`].
    Rerun {
        config: RunConfig,
        then: Option<Then>,
    },
    /// Rerun on a coverage run's tab: the workspace starts it again
    /// through [`RunView::run_job`].
    RerunJob,
    /// The dependencies of a configuration to debug or to test have run,
    /// all of them well: the workspace starts its session or its tests.
    DependenciesDone(RunConfig, Then),
    /// A link clicked: a URL for the desktop, a file for the editor.
    OpenLink(Target),
    /// The C# and F# pack: a step that failed said why in a line its type
    /// knows (`pack::run_notice`: a .NET build for want of a restore); the
    /// workspace says it as a notification, once a run.
    Said(String),
    /// The click on what a step that ended offers (`pack::run_offer`: a
    /// request's response as a document): the workspace does it, reading
    /// [`RunView::step_output`].
    Offered,
}

/// What starts after a tab's steps, which are then only the
/// configuration's dependencies: its debug session (M8), or its tests in
/// the Tests tool (M9; Fleet, which has no Tests tool, ran a test row's
/// `cargo test` as one more block of the same tab).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    Debug,
    Tests,
}

/// One configuration a run tab runs: its name (the tab's title while it
/// runs), its type (the tab's icon) and its command.
#[derive(Clone, Debug, PartialEq)]
pub struct RunStep {
    pub name: String,
    pub kind: String,
    pub command: Command,
}

/// A fix the tool asks the workspace to apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixRequest {
    pub fix: Fix,
    /// The cargo workspace's root, which rustc's file names are relative to.
    pub root: PathBuf,
    /// The fix's number in the tab, for [`RunView::fix_done`].
    pub index: usize,
    pub view: WeakEntity<RunView>,
}

/// Where a fix stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FixState {
    Offered,
    Applying,
    Applied,
    /// Not applied, and why.
    Refused(String),
}

/// A machine-applicable suggestion the output offers.
struct OfferedFix {
    fix: Fix,
    root: PathBuf,
    state: FixState,
}

/// A line of the output: text (stderr's marked), a fix's row, or the
/// command line of a `dependsOn` chain's next configuration (a new block).
#[derive(Clone, Debug, PartialEq)]
enum OutLine {
    Text(SharedString, bool),
    Fix(usize),
    Command(SharedString),
    /// WEEP's own words in the output: the chain ended early
    /// ([`halt_note`]), whether by a failure (else the user's stop); or,
    /// not failed, what a step says before it runs
    /// (`pack::start_notice`).
    Note(SharedString, bool),
    /// What a step that ended offers, in WEEP's words: a row in the link
    /// colour a click takes ([`RunViewEvent::Offered`]).
    Offer(SharedString),
}

/// The longest line, in bytes, whose links are read: one of megabytes (a
/// response's body) would hold the window up.
const MAX_LINKED: usize = 64 * 1024;

/// A [`Row::fix`] that is no fix of the compiler's but the step's offer
/// ([`OutLine::Offer`]): drawn and clicked as a fix's row is.
const OFFER: usize = usize::MAX;

/// The text of a fix's row.
pub fn fix_row_text(message: &str, state: &FixState) -> String {
    match state {
        FixState::Offered => format!("Apply fix: {message}"),
        FixState::Applying => format!("Applying fix: {message}"),
        FixState::Applied => format!("Fix applied: {message}"),
        FixState::Refused(why) => format!("Fix not applied: {why}"),
    }
}

/// One row of the tool's text.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    kind: RunLineKind,
    text: SharedString,
    /// M9: the row offers fix `n` (or says how it went).
    fix: Option<usize>,
    /// The step whose output it is (its working directory for the links).
    step: usize,
    /// A row of WEEP's words ([`OutLine::Note`]): whether by a failure.
    note: Option<bool>,
}

/// The number of the next start: what ran last is the one with the
/// highest ([`RunView::started`], the Tests tool's).
pub fn next_start() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The type a coverage run's tab names in its tooltip.
const JOB_KIND: &str = "coverage";

/// A coverage run's processes as this tab watches them.
struct JobTab {
    watched: Watched,
    /// A command of it has started.
    begun: bool,
    /// It is over ([`RunView::job_done`]).
    done: bool,
}

pub struct RunView {
    /// When it was last started, among all runs ([`next_start`]).
    started: u64,
    /// What the tab runs, one after another: a configuration's
    /// dependencies, then itself (`dependsOn`); one step for most.
    steps: Vec<RunStep>,
    /// The step running (or the last one run).
    at: usize,
    /// Stopped: no further step starts (Stop, closing, quitting, or the
    /// chain ended at a failed step).
    stopped: std::cell::Cell<bool>,
    /// A step ended well and the next one starts once this update is over.
    pending: bool,
    /// The configuration a `dependsOn` start was for, and what starts
    /// after its dependencies, for Rerun.
    replan: Option<(RunConfig, Option<Then>)>,
    /// The configuration to debug or test once the steps (its
    /// dependencies) end well.
    then: Option<(RunConfig, Then)>,
    run: Option<Run>,
    /// The output, stderr's lines marked, and the fixes' rows.
    lines: Vec<OutLine>,
    /// M9: the run prints cargo's JSON messages.
    json: bool,
    /// M9: the fixes the output offers.
    fixes: Vec<OfferedFix>,
    /// M9: rendered diagnostics already shown (a lib and its tests report
    /// the same warning).
    seen_diagnostics: HashSet<String>,
    /// M9: each package manifest's workspace root.
    roots: HashMap<PathBuf, PathBuf>,
    /// M12: the compiler's messages of this run, each with its workspace
    /// root, for the Problems tool; `None` while no step printed any in
    /// JSON (the run was no build).
    compiler: Option<Vec<(PathBuf, cargo_messages::Diagnostic)>>,
    /// C and C++: the step's compiler messages read from its text (a
    /// CMake build's), with the folder their files are under.
    text_messages: Option<(crate::pack::TextMessages, PathBuf)>,
    /// The step's command line and what a line of its output said of a
    /// failure (`pack::run_notice`), said when the step fails.
    step_args: Vec<String>,
    notice: Option<String>,
    end: Option<StepEnd>,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    _pump: Option<Task<()>>,
    /// M8: the debug session this tab shows, in place of a process.
    debug: Option<Entity<DebugSession>>,
    /// The coverage run this tab shows, in place of a process.
    job: Option<JobTab>,
    _debug_observer: Option<Subscription>,
    /// The tui skin's body in whole cells, as last laid out.
    tui_grid: std::rc::Rc<std::cell::Cell<(usize, usize)>>,
    /// The lists' scroll bars on the island's frame (the tui skin).
    tui_bars: crate::skin::FrameBars,
    /// The tui skin's first visible output row (rule 6: whole rows).
    tui_scroll: RowScroll,
    /// The links of each row shown, read when the row first came into view
    /// (or changed): its text, its step and its links.
    links: HashMap<usize, (SharedString, usize, Rc<Vec<Link>>)>,
    /// How each output row wraps, kept while its text and the columns are
    /// the same.
    wraps: Wraps,
    /// The workspace's root: where relative paths are looked for after the
    /// step's working directory and cargo's workspace roots.
    link_root: Option<PathBuf>,
    /// The places the languages present print their own way (a .NET stack
    /// frame's `in <path>:line <n>`; `pack::Present::link_forms`).
    link_forms: Rc<[links::LineForm]>,
    /// The link under the pointer (its row and its index there), and
    /// whether Ctrl (Cmd) is held.
    hover_link: Option<(usize, usize)>,
    link_mods: bool,
}

impl EventEmitter<RunViewEvent> for RunView {}

impl Focusable for RunView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl RunView {
    /// A tab running `steps` one after another (`dependsOn`: the
    /// dependencies, then the configuration, or only the dependencies of
    /// `then`'s); `replan` is what Rerun orders again.
    pub fn with_steps(
        steps: Vec<RunStep>,
        replan: Option<(RunConfig, Option<Then>)>,
        then: Option<(RunConfig, Then)>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::empty(steps, cx);
        view.replan = replan;
        view.then = then;
        view.start(cx);
        view
    }

    fn empty(steps: Vec<RunStep>, cx: &mut Context<Self>) -> Self {
        RunView {
            started: next_start(),
            steps,
            at: 0,
            stopped: Default::default(),
            pending: false,
            replan: None,
            then: None,
            run: None,
            lines: Vec::new(),
            json: false,
            fixes: Vec::new(),
            seen_diagnostics: HashSet::new(),
            roots: HashMap::new(),
            compiler: None,
            text_messages: None,
            step_args: Vec::new(),
            notice: None,
            end: None,
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            _pump: None,
            debug: None,
            job: None,
            _debug_observer: None,
            tui_grid: Default::default(),
            tui_bars: Default::default(),
            tui_scroll: RowScroll::default(),
            links: HashMap::new(),
            wraps: Wraps::default(),
            link_root: None,
            link_forms: Rc::from([]),
            hover_link: None,
            link_mods: false,
        }
    }

    /// M8: a debug session's tab.
    pub fn for_debug(
        name: String,
        kind: String,
        session: Entity<DebugSession>,
        cx: &mut Context<Self>,
    ) -> Self {
        let step = RunStep {
            name,
            kind,
            command: Command::shell("", std::path::Path::new(".")),
        };
        let mut view = Self::empty(vec![step], cx);
        view.set_debug(session, cx);
        view
    }

    /// A coverage run's tab named `name`, for [`RunView::run_job`].
    pub fn for_job(name: String, cx: &mut Context<Self>) -> Self {
        let step = RunStep {
            name,
            kind: JOB_KIND.into(),
            command: Command::shell("", std::path::Path::new(".")),
        };
        Self::empty(vec![step], cx)
    }

    /// Starts a coverage run in this tab over whatever it ran, `what`
    /// standing in the first command line's place until there is one. The
    /// job's code runs its processes with the end returned and the owner
    /// then says how it went ([`RunView::job_done`]).
    pub fn run_job(&mut self, name: String, what: String, cx: &mut Context<Self>) -> Worker {
        self.stop_process();
        self.run = None;
        self.clear_output();
        self.end = None;
        self.stopped.set(false);
        self.started = next_start();
        let mut command = Command::shell("", std::path::Path::new("."));
        command.display = what;
        self.at = 0;
        self.steps = vec![RunStep {
            name,
            kind: JOB_KIND.into(),
            command,
        }];
        let (tx, mut rx) = unbounded::<()>();
        let (watched, worker) = watched(move || {
            let _ = tx.unbounded_send(());
        });
        self.job = Some(JobTab {
            watched,
            begun: false,
            done: false,
        });
        self._pump = Some(cx.spawn(async move |this, cx| {
            while rx.next().await.is_some() {
                if this.update(cx, |view, cx| view.drain_job(cx)).is_err() {
                    break;
                }
            }
        }));
        cx.notify();
        worker
    }

    /// What the coverage run did since the last time: a block a command,
    /// its lines under it.
    fn drain_job(&mut self, cx: &mut Context<Self>) {
        let Some(job) = &mut self.job else {
            return;
        };
        for event in job.watched.poll() {
            match event {
                WatchedEvent::Started(command) => {
                    // Said before the output, as `start` does.
                    let said = crate::pack::start_notice(None, &command);
                    if job.begun {
                        self.lines
                            .push(OutLine::Command(command.display.clone().into()));
                        let step = RunStep {
                            command,
                            ..self.steps[self.at].clone()
                        };
                        self.steps.push(step);
                        self.at += 1;
                    } else {
                        self.steps[self.at].command = command;
                    }
                    job.begun = true;
                    if let Some(said) = said {
                        self.lines.push(OutLine::Note(said.into(), false));
                    }
                }
                WatchedEvent::Line(line) => self.lines.push(OutLine::Text(line.into(), false)),
                WatchedEvent::Stderr(line) => self.lines.push(OutLine::Text(line.into(), true)),
            }
        }
        cx.notify();
    }

    /// The coverage run is over: `failed` says why it measured nothing, a
    /// line each under its output; `tests_failed` that its tests did, which
    /// the output says itself.
    pub fn job_done(&mut self, failed: Option<&str>, tests_failed: bool, cx: &mut Context<Self>) {
        self.drain_job(cx);
        let Some(job) = &mut self.job else {
            return;
        };
        job.done = true;
        if job.watched.stopped() {
            self.end = Some(StepEnd::Stopped);
        } else if let Some(why) = failed {
            for line in why.lines() {
                self.lines
                    .push(OutLine::Note(line.to_string().into(), true));
            }
        } else {
            self.end = Some(StepEnd::Exited(i32::from(tests_failed)));
        }
        cx.notify();
    }

    /// Whether the coverage run was stopped (its tab closed, too).
    pub fn job_stopped(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.watched.stopped())
    }

    /// When the tab was last started ([`next_start`]).
    pub fn started(&self) -> u64 {
        self.started
    }

    /// Whether the tab shows the debug session `session`, started again
    /// now by another hand than its Rerun.
    pub fn restarted(&mut self, session: &Entity<DebugSession>) {
        if self.debug.as_ref() == Some(session) {
            self.started = next_start();
            self.wraps = Wraps::default();
        }
    }

    /// Shows `session` in this tab (a debug run reusing a finished tab of
    /// the same name).
    pub fn set_debug(&mut self, session: Entity<DebugSession>, cx: &mut Context<Self>) {
        self.stop_process();
        self.run = None;
        self._pump = None;
        self.clear_output();
        self.end = None;
        self.replan = None;
        self.then = None;
        self.pending = false;
        self.job = None;
        self.started = next_start();
        self._debug_observer = Some(cx.observe(&session, |_, _, cx| cx.notify()));
        self.debug = Some(session);
        cx.notify();
    }

    /// The tab's title: the configuration running now (Fleet's chain tab
    /// read `lint`, then `build`, then `deploy`), else the last one run.
    pub fn name(&self) -> &str {
        &self.steps[self.at].name
    }

    /// The workspace's root, for the links' relative paths.
    pub fn set_link_root(&mut self, root: PathBuf) {
        self.link_root = Some(root);
    }

    /// The languages' own forms of a place, for the links read from now on.
    /// The rows' links are read again with them where they changed.
    pub fn set_link_forms(&mut self, forms: Rc<[links::LineForm]>) {
        if *self.link_forms != *forms {
            self.link_forms = forms;
            self.links.clear();
        }
    }

    /// Where relative paths in step `step`'s output are looked for: that
    /// step's working directory (a dependency may have its own), cargo's
    /// workspace roots (rustc's paths are relative to them), then the
    /// workspace's root.
    fn link_bases(&self, step: usize) -> Vec<PathBuf> {
        let mut bases = Vec::new();
        if self.debug.is_none() {
            bases.extend(self.steps.get(step).map(|s| s.command.cwd.clone()));
        }
        let mut roots: Vec<&PathBuf> = self.roots.values().collect();
        roots.sort();
        for root in roots.into_iter().chain(self.link_root.as_ref()) {
            if !bases.contains(root) {
                bases.push(root.clone());
            }
        }
        bases
    }

    /// Reads the links of row `ix`, about to be drawn, unless they were
    /// read and the row is the same (a fix's row, a rerun, the next step
    /// change it). Command lines and fixes' rows have none. Only a row in
    /// view is read: each path in it is looked for on the disk.
    fn read_links(&mut self, ix: usize, row: &Row) {
        let line = self.wraps.text(ix);
        let same = self
            .links
            .get(&ix)
            .is_some_and(|(text, step, _)| text == line && *step == row.step);
        if same {
            return;
        }
        if self.hover_link.is_some_and(|(at, _)| at == ix) {
            self.hover_link = None;
        }
        let plain = row.kind != RunLineKind::Command
            && row.fix.is_none()
            && row.note.is_none()
            && line.len() <= MAX_LINKED;
        let found = if plain {
            let bases = self.link_bases(row.step);
            let home = links::home_dir();
            let resolver = Resolver {
                bases: &bases,
                home: home.as_deref(),
                is_file: &Resolver::disk,
                forms: &self.link_forms,
            };
            links::find_links(line, &resolver)
        } else {
            Vec::new()
        };
        self.links
            .insert(ix, (line.clone(), row.step, Rc::new(found)));
    }

    fn set_link_mods(&mut self, held: bool, cx: &mut Context<Self>) {
        if self.link_mods != held {
            self.link_mods = held;
            if self.hover_link.is_some() {
                cx.notify();
            }
        }
    }

    /// A shown row: `piece.text`, its links' parts as their own spans, as
    /// the terminal shows links (Fleet's terminal form: an underlined link
    /// in the row's colour opened by a click, a path in `link`'s opened by
    /// Ctrl+click, the hovered one with Ctrl as `link.hovered`).
    fn line_element(&self, piece: &Piece, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let links = self
            .links
            .get(&piece.source)
            .map(|(_, _, l)| l.clone())
            .unwrap_or_default();
        let parts = link_parts(&links, piece.pad, &piece.span);
        if parts.is_empty() {
            return div().child(piece.text.clone());
        }
        let chars: Vec<char> = piece.text.chars().collect();
        let text = |r: Range<usize>| -> SharedString {
            chars[r.start.min(chars.len())..r.end.min(chars.len())]
                .iter()
                .collect::<String>()
                .into()
        };
        let mut children: Vec<gpui::AnyElement> = Vec::new();
        let mut at = 0;
        for (k, (local, ix)) in parts.into_iter().enumerate() {
            if local.start > at {
                children.push(
                    div()
                        .flex_shrink_0()
                        .child(text(at..local.start))
                        .into_any_element(),
                );
            }
            at = local.end;
            let key = (piece.source, ix);
            let kind = links[ix].kind;
            let hovered = self.link_mods && self.hover_link == Some(key);
            let target = links[ix].target.clone();
            children.push(
                div()
                    .flex_shrink_0()
                    .id(ElementId::NamedInteger(
                        // A wrapped line's rows each hold a part of the link:
                        // the row's start tells their ids apart.
                        SharedString::from(format!(
                            "run-link-{}-{}-{}",
                            piece.source, ix, piece.span.start
                        )),
                        k as u64,
                    ))
                    .when(hovered, |d| {
                        d.text_color(theme.link)
                            .underline()
                            .text_decoration_color(theme.link_underline)
                    })
                    .when(!hovered && kind == Kind::Underlined, |d| d.underline())
                    .when(!hovered && kind == Kind::Path, |d| d.text_color(theme.link))
                    .when(hovered || kind == Kind::Underlined, |d| d.cursor_pointer())
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        let before = this.hover_link;
                        if *hovered {
                            this.hover_link = Some(key);
                        } else if this.hover_link == Some(key) {
                            this.hover_link = None;
                        }
                        if before != this.hover_link && this.link_mods {
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |_, event: &ClickEvent, _, cx| {
                        if kind == Kind::Underlined || event.modifiers().secondary(cx) {
                            cx.emit(RunViewEvent::OpenLink(target.clone()));
                        }
                    }))
                    .child(text(local))
                    .into_any_element(),
            );
        }
        if at < chars.len() {
            children.push(
                div()
                    .flex_shrink_0()
                    .child(text(at..chars.len()))
                    .into_any_element(),
            );
        }
        div().flex().children(children)
    }

    pub fn kind(&self) -> &str {
        &self.steps[self.at].kind
    }

    /// The tab's icon: the current step's type's, or what its command
    /// says (`run_popup::step_icon`).
    pub fn icon(&self) -> &'static str {
        if self.job.is_some() {
            return "weep/coverage";
        }
        let step = &self.steps[self.at];
        crate::run_popup::step_icon(&step.kind, &step.command)
    }

    /// The name a later start of the same configuration looks for to reuse
    /// a finished tab: the configuration a `dependsOn` start was for.
    pub fn start_name(&self) -> &str {
        match &self.replan {
            Some((config, None | Some(Then::Tests))) => &config.name,
            _ => self.name(),
        }
    }

    /// The tab runs, or will start its next step.
    pub fn running(&self, cx: &App) -> bool {
        if let Some(job) = &self.job {
            return !job.done;
        }
        match &self.debug {
            Some(session) => session.read(cx).running(),
            None => {
                self.run.as_ref().is_some_and(|r| !r.exited())
                    || (self.pending && !self.stopped.get())
            }
        }
    }

    /// More may start after the step running now: a step, or the session
    /// of the configuration whose dependencies these are; or the tab is a
    /// coverage run's, whose result has only this window to go to.
    pub fn chain_pending(&self) -> bool {
        if let Some(job) = &self.job {
            return !job.done;
        }
        self.debug.is_none() && !self.stopped.get() && self.at + 1 < self.chain_len()
    }

    /// The chain's steps, the session it debugs after them counted as one.
    fn chain_len(&self) -> usize {
        self.steps.len() + usize::from(self.then.is_some())
    }

    fn job_failed(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.done) && self.end.is_none()
    }

    pub fn failed(&self, cx: &App) -> bool {
        match &self.debug {
            Some(session) => session.read(cx).failed(),
            None => self.job_failed() || self.end.is_some_and(step_failed),
        }
    }

    /// Starts the tab over (`run/rerun`, the button): a debug session's tab
    /// asks the workspace to restart the session, a `dependsOn` start's
    /// asks it to order the configuration again; otherwise the same steps.
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.debug.clone() {
            cx.emit(RunViewEvent::DebugRestart(session));
            return;
        }
        if self.job.is_some() {
            cx.emit(RunViewEvent::RerunJob);
            return;
        }
        if let Some((config, then)) = self.replan.clone() {
            cx.emit(RunViewEvent::Rerun { config, then });
            return;
        }
        let steps = std::mem::take(&mut self.steps);
        self.set_steps(steps, None, None, cx);
    }

    /// Runs `steps` in this tab from the first, over whatever it ran.
    pub fn set_steps(
        &mut self,
        steps: Vec<RunStep>,
        replan: Option<(RunConfig, Option<Then>)>,
        then: Option<(RunConfig, Then)>,
        cx: &mut Context<Self>,
    ) {
        self.stop(cx);
        self.debug = None;
        self.job = None;
        self.started = next_start();
        self._debug_observer = None;
        self.steps = steps;
        self.at = 0;
        self.stopped.set(false);
        self.pending = false;
        self.replan = replan;
        self.then = then;
        self.clear_output();
        self.end = None;
        self.start(cx);
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        match self.debug.clone() {
            Some(session) => session.update(cx, |s, cx| s.stop(cx)),
            None => self.stop_process(),
        }
    }

    /// Stops the tab's process, if it has one (not a debug session), and
    /// whatever was to start after it.
    pub fn stop_process(&self) {
        self.stopped.set(true);
        if let Some(run) = &self.run {
            run.kill();
        }
        if let Some(job) = &self.job {
            job.watched.stop();
        }
    }

    /// What a window's close would end and lose here, to be asked about:
    /// a coverage run that goes on.
    pub fn lost_with_window(&self) -> bool {
        self.job.as_ref().is_some_and(|job| !job.done)
    }

    /// Hands the tab's process over as its window closes; nothing starts
    /// after it.
    pub fn take_run(&mut self) -> Option<Run> {
        self.stopped.set(true);
        self._pump = None;
        self.run.take()
    }

    /// The rows the tool shows: a process's command line, its start error
    /// and output; or a debug session's `output`.
    fn rows(&self, cx: &App) -> Vec<Row> {
        if let Some(session) = &self.debug {
            return session
                .read(cx)
                .output
                .iter()
                .map(|l| Row {
                    kind: l.kind,
                    text: l.text.clone(),
                    fix: None,
                    step: 0,
                    note: None,
                })
                .collect();
        }
        let mut rows = vec![Row {
            kind: RunLineKind::Command,
            text: self.steps[0].command.display.clone().into(),
            fix: None,
            step: 0,
            note: None,
        }];
        // Each step's command line opens its block: the rows under it are
        // that step's.
        let mut step = 0;
        rows.extend(self.lines.iter().map(|line| match line {
            OutLine::Command(text) => {
                step += 1;
                Row {
                    kind: RunLineKind::Command,
                    text: text.clone(),
                    fix: None,
                    step,
                    note: None,
                }
            }
            OutLine::Text(text, err) => Row {
                kind: if *err {
                    RunLineKind::Stderr
                } else {
                    RunLineKind::Stdout
                },
                text: text.clone(),
                fix: None,
                step,
                note: None,
            },
            OutLine::Fix(ix) => {
                let f = &self.fixes[*ix];
                Row {
                    kind: RunLineKind::Stdout,
                    text: fix_row_text(&f.fix.message, &f.state).into(),
                    fix: Some(*ix),
                    step,
                    note: None,
                }
            }
            OutLine::Offer(text) => Row {
                kind: RunLineKind::Stdout,
                text: text.clone(),
                fix: Some(OFFER),
                step,
                note: None,
            },
            OutLine::Note(text, failed) => Row {
                kind: RunLineKind::Stdout,
                text: text.clone(),
                fix: None,
                step,
                note: Some(*failed),
            },
        }));
        rows
    }

    /// The standard output of the step last started, a line a row.
    pub fn step_output(&self) -> String {
        let from = self
            .lines
            .iter()
            .rposition(|line| matches!(line, OutLine::Command(_)))
            .map_or(0, |ix| ix + 1);
        let mut out = String::new();
        for line in &self.lines[from..] {
            if let OutLine::Text(text, false) = line {
                out.push_str(text);
                out.push('\n');
            }
        }
        out
    }

    fn clear_output(&mut self) {
        self.lines.clear();
        self.links.clear();
        self.wraps = Wraps::default();
        self.fixes.clear();
        self.seen_diagnostics.clear();
        self.compiler = None;
    }

    /// M12: what the compiler said in this run, each message with the
    /// folder its file names are under; `None` for a run that built
    /// nothing under JSON messages.
    pub fn compiler_messages(&self) -> Option<&[(PathBuf, cargo_messages::Diagnostic)]> {
        self.compiler.as_deref()
    }

    /// C and C++: a line of a step whose compiler messages are text (a
    /// CMake build's), or its end (`None`), read into the run's messages
    /// for the Problems tool; the line itself shows as it is.
    fn read_text_messages(&mut self, line: Option<&str>) {
        let Some((reader, root)) = &mut self.text_messages else {
            return;
        };
        let found = match line {
            Some(line) => reader.feed(line),
            None => reader.finish(),
        };
        if let Some(seen) = &mut self.compiler {
            seen.extend(found.into_iter().map(|d| (root.clone(), d)));
        }
    }

    /// The `"type"` of the step that runs, or ran last.
    pub fn step_kind(&self) -> Option<&str> {
        self.steps.get(self.at).map(|s| s.kind.as_str())
    }

    /// The command of the step that runs, or ran last.
    pub fn step_command(&self) -> Option<&weep_run::Command> {
        self.steps.get(self.at).map(|s| &s.command)
    }

    /// M9: a line of stdout under cargo's JSON messages: a diagnostic's
    /// text and its fixes' rows, nothing for cargo's other messages, the
    /// line itself for a program's own output.
    fn json_line(&mut self, line: String) {
        match cargo_messages::parse_line(&line) {
            CargoMessage::Compiler(m) => {
                let d = &m.diagnostic;
                let Some(rendered) = d.rendered.as_ref() else {
                    return;
                };
                if !self.seen_diagnostics.insert(rendered.clone()) {
                    return;
                }
                let text = cargo_messages::strip_ansi(rendered);
                for l in text.trim_end_matches('\n').split('\n') {
                    self.lines.push(OutLine::Text(l.to_string().into(), true));
                }
                let root = self
                    .roots
                    .entry(m.manifest_path.clone())
                    .or_insert_with(|| cargo_messages::workspace_root_of(&m.manifest_path))
                    .clone();
                if let Some(seen) = &mut self.compiler {
                    seen.push((root.clone(), d.clone()));
                }
                for fix in d.machine_applicable_fixes() {
                    self.lines.push(OutLine::Fix(self.fixes.len()));
                    self.fixes.push(OfferedFix {
                        fix,
                        root: root.clone(),
                        state: FixState::Offered,
                    });
                }
            }
            CargoMessage::Text(text) => self.lines.push(OutLine::Text(text.into(), false)),
            _ => {}
        }
    }

    /// M9: asks the workspace to apply fix `ix` (a click on its row).
    fn request_fix(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix == OFFER {
            cx.emit(RunViewEvent::Offered);
            return;
        }
        let Some(f) = self.fixes.get_mut(ix) else {
            return;
        };
        if f.state != FixState::Offered {
            return;
        }
        f.state = FixState::Applying;
        let request = FixRequest {
            fix: f.fix.clone(),
            root: f.root.clone(),
            index: ix,
            view: cx.entity().downgrade(),
        };
        cx.emit(RunViewEvent::ApplyFix(request));
        cx.notify();
    }

    /// M9: `weep/run/apply-fix`: the first fix the output still offers.
    /// Whether there was one.
    pub fn apply_first_fix(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(ix) = self.fixes.iter().position(|f| f.state == FixState::Offered) else {
            return false;
        };
        self.request_fix(ix, cx);
        true
    }

    /// M9: the workspace's answer to [`RunViewEvent::ApplyFix`].
    pub fn fix_done(&mut self, index: usize, result: Result<(), String>, cx: &mut Context<Self>) {
        if let Some(f) = self.fixes.get_mut(index) {
            f.state = match result {
                Ok(()) => FixState::Applied,
                Err(why) => FixState::Refused(why),
            };
            cx.notify();
        }
    }

    /// M9: a fix row's colour: the link while offered.
    fn fix_color(&self, ix: usize, theme: &Theme) -> Hsla {
        if ix == OFFER {
            return theme.link;
        }
        match self.fixes.get(ix).map(|f| &f.state) {
            Some(FixState::Offered) => theme.link,
            Some(FixState::Applied) => theme.text_positive,
            Some(FixState::Refused(_)) => theme.text_dangerous,
            _ => theme.text_secondary,
        }
    }

    /// A row's colour: command lines in `text.secondary`, stderr in the
    /// terminal's ANSI red (batch 13: cargo's "Finished" measured (209, 73,
    /// 79), `terminal.ansiColors.foreground.ansiRed` as WEEP's own shots
    /// render it), the rest in `text.primary`. The chain's end row (WEEP's,
    /// an estimate): a failure's in `text.dangerous`, a stop's in
    /// `text.secondary`.
    fn row_color(kind: RunLineKind, note: Option<bool>, theme: &Theme) -> Hsla {
        match (note, kind) {
            (Some(true), _) => theme.text_dangerous,
            (Some(false), _) => theme.text_secondary,
            (None, RunLineKind::Command) => theme.text_secondary,
            (None, RunLineKind::Stdout) => theme.text_primary,
            (None, RunLineKind::Stderr) => theme.terminal_fg[1],
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let (tx, rx) = unbounded::<()>();
        let wake = move || {
            let _ = tx.unbounded_send(());
        };
        // M9: a cargo build prints its JSON messages, for the fixes. M11:
        // whose rows the step's type is, the language table says.
        let step = &self.steps[self.at];
        let mut command = step.command.clone();
        self.json = false;
        if let Some(tool) = crate::pack::build_tool_of_run_type(&step.kind) {
            if let Some(args) = (tool.with_messages)(&command.args) {
                command.args = args;
                self.json = true;
                self.compiler.get_or_insert_with(Vec::new);
            }
        }
        // C and C++: a CMake build's messages are its text's; a build
        // tool's text lines (the Go pack's `go build`, `go vet`) too.
        self.text_messages = crate::pack::text_messages(&step.kind, &command).map(|reader| {
            self.compiler.get_or_insert_with(Vec::new);
            (reader, command.cwd.clone())
        });
        self.step_args = command.args.clone();
        self.notice = None;
        // The Java and Kotlin pack: the machine's Gradle or Maven started
        // in place of a wrapper not downloaded, said before the output
        // (`pack::start_notice`, decision 39), as a chain's end is.
        if let Some(said) = crate::pack::start_notice(Some(&step.kind), &command) {
            self.lines.push(OutLine::Note(said.into(), false));
        }
        // Docker: a container outlives its client, so Stop asks Docker
        // (`weep_docker::stop`); the tab shows the line without the file
        // its id is written to.
        let stopper = weep_run::docker::is_row(&step.kind)
            .then(crate::workspace::docker_run_folder)
            .flatten()
            .and_then(|folder| {
                let Command {
                    program, args, cwd, ..
                } = &mut command;
                weep_docker::stop::guard(program, args, cwd, &folder)
            });
        // M10: through the chosen toolchain, a dependency's step too.
        match Run::spawn(&command, wake) {
            Ok(run) => {
                if let Some(stopper) = stopper {
                    run.set_stopper(stopper);
                }
                self.run = Some(run);
                self._pump = Some(Self::pump(rx, cx));
            }
            Err(e) => {
                self.run = None;
                self._pump = None;
                self.lines
                    .push(OutLine::Text(format!("Could not start: {e}").into(), true));
                self.ended(None, cx);
            }
        }
        cx.notify();
    }

    /// The step's process ended (or could not start): after an exit 0 the
    /// next step starts once this update is over, unless the tab is
    /// stopped by then; any other end ends the chain here.
    fn ended(&mut self, code: Option<i32>, cx: &mut Context<Self>) {
        let end = StepEnd::of(self.stopped.get(), self.run.is_some(), code);
        self.end = Some(end);
        cx.emit(RunViewEvent::Exited(code));
        if self.debug.is_some() {
            return;
        }
        // What the step offers now that it has ended (a request's
        // response as a document), under its output.
        let offer = self
            .steps
            .get(self.at)
            .and_then(|step| crate::pack::run_offer(&step.kind, &|| self.step_output()));
        if let Some(offer) = offer {
            self.lines.push(OutLine::Offer(offer.into()));
        }
        if next_step(self.at, self.chain_len(), end).is_none() {
            self.halt(end);
            return;
        }
        self.pending = true;
        let this = cx.entity().downgrade();
        cx.defer(move |cx| {
            let _ = this.update(cx, |view, cx| view.advance(cx));
        });
    }

    /// The chain ended at its step `at` as `end`: when anything was left to
    /// start, a row says which step ended it, how, and what did not run;
    /// the tab's title and badge stay on that step.
    fn halt(&mut self, end: StepEnd) {
        self.pending = false;
        self.end = Some(end);
        let mut not_run: Vec<&str> = self
            .steps
            .get(self.at + 1..)
            .unwrap_or_default()
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        let mut not_debugged = None;
        match &self.then {
            Some((config, Then::Debug)) => not_debugged = Some(config.name.as_str()),
            Some((config, Then::Tests)) => not_run.push(&config.name),
            None => {}
        }
        if let Some(text) = halt_note(&self.steps[self.at].name, end, &not_run, not_debugged) {
            let failed = end != StepEnd::Stopped;
            self.lines.push(OutLine::Note(text.into(), failed));
        }
        self.then = None;
        self.stopped.set(true);
    }

    /// Starts the chain's next step in this tab (its command line opening
    /// a block under the last one's output, as Fleet's tab showed it), or,
    /// past the last, asks for the session or the tests the dependencies
    /// were for; a
    /// stop meanwhile ends the chain.
    fn advance(&mut self, cx: &mut Context<Self>) {
        if !self.pending || self.run.as_ref().is_some_and(|r| !r.exited()) {
            return;
        }
        self.pending = false;
        if self.stopped.get() {
            self.halt(StepEnd::Stopped);
            cx.notify();
            return;
        }
        let next = self.at + 1;
        if next < self.steps.len() {
            self.at = next;
            self.end = None;
            let line = self.steps[next].command.display.clone();
            self.lines.push(OutLine::Command(line.into()));
            self.start(cx);
        } else if let Some((config, then)) = self.then.take() {
            cx.emit(RunViewEvent::DependenciesDone(config, then));
        }
        cx.notify();
    }

    /// Drains the process's events whenever its threads wake the view.
    fn pump(mut rx: UnboundedReceiver<()>, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            while rx.next().await.is_some() {
                let go_on = this.update(cx, |view, cx| view.drain(cx));
                if !matches!(go_on, Ok(true)) {
                    break;
                }
            }
        })
    }

    fn drain(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(run) = &mut self.run else {
            return false;
        };
        let events = run.poll();
        if events.is_empty() {
            return true;
        }
        let mut go_on = true;
        for event in events {
            match &event {
                Event::Line(line) | Event::Stderr(line) => {
                    self.read_text_messages(Some(line));
                    if self.notice.is_none() {
                        let kind = self.steps.get(self.at).map(|s| s.kind.as_str());
                        self.notice = kind
                            .and_then(|kind| crate::pack::run_notice(kind, line, &self.step_args));
                    }
                }
                Event::Exited(code) => {
                    self.read_text_messages(None);
                    if *code != Some(0) && !self.stopped.get() {
                        if let Some(notice) = self.notice.take() {
                            cx.emit(RunViewEvent::Said(notice));
                        }
                    }
                }
            }
            let plain = |line: String| match &self.text_messages {
                Some((reader, _)) if reader.colours() => cargo_messages::strip_ansi(&line),
                _ => line,
            };
            match event {
                Event::Line(line) if self.json => self.json_line(line),
                Event::Line(line) => {
                    let line = plain(line);
                    self.lines.push(OutLine::Text(line.into(), false))
                }
                Event::Stderr(line) => {
                    let line = plain(line);
                    // Docker's progress comes on standard error too.
                    let kind = self.steps.get(self.at).map_or("", |s| s.kind.as_str());
                    let err = !weep_run::docker::is_progress(kind, &line);
                    self.lines.push(OutLine::Text(line.into(), err))
                }
                Event::Exited(code) => {
                    self.ended(code, cx);
                    go_on = false;
                }
            }
        }
        cx.notify();
        go_on
    }
}

/// An output line in rows of at most `cols` columns, as Fleet's run tool
/// wraps it (batch 13, debug-fleet-stopped: cargo's `    Finished `dev`
/// profile [unoptimized + debuginfo] target(s) in 0.08s` on a 65-column body
/// ends its first row at `in` and puts `0.08s` on the next at column 5).
/// The break is the editor's soft wrap's (`editor.rs` `wrap_points`): a
/// blank that crosses the limit starts the next row, else the row ends
/// after its last blank, else at the limit. Each row after the first starts
/// with the line's own leading blanks, the hanging indent: the 4 of cargo's
/// right-aligned verb plus the kept blank put `0.08s` at column 5 (a fixed
/// indent of 5 would read the same in that one line: an estimate). An
/// indent past half the row is dropped (estimate) so a row keeps room.
/// One column per char after expanding tabs.
/// The tool lays out [`wrap_spans`], the same rows as parts of the line.
#[cfg_attr(not(test), allow(dead_code))]
pub fn wrap_hanging(text: &str, cols: usize) -> Vec<String> {
    let expanded = expanded_output(text);
    let text = expanded.as_deref().unwrap_or(text);
    let chars: Vec<char> = text.chars().collect();
    wrap_spans(text, cols)
        .into_iter()
        .map(|(pad, span)| {
            std::iter::repeat_n(' ', pad)
                .chain(chars[span].iter().copied())
                .collect()
        })
        .collect()
}

/// [`wrap_hanging`]'s rows as the blanks each starts with and the chars of
/// the line it shows after them.
pub(crate) fn wrap_spans(text: &str, cols: usize) -> Vec<(usize, Range<usize>)> {
    let cols = cols.max(1);
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= cols {
        return vec![(0, 0..chars.len())];
    }
    let blank = |c: char| c == ' ' || c == '\t';
    let lead = chars.iter().take_while(|c| blank(**c)).count();
    let indent = if lead * 2 > cols { 0 } else { lead };
    let mut rows = Vec::new();
    let mut start = 0;
    let mut width = cols;
    loop {
        let row = |end: usize| (if start == 0 { 0 } else { indent }, start..end);
        if chars.len() - start <= width {
            rows.push(row(chars.len()));
            return rows;
        }
        let limit = start + width;
        // The first row's own indent is no place to break.
        let from = if start == 0 { lead.max(1) } else { start + 1 };
        let at = if blank(chars[limit]) {
            limit
        } else {
            match (from..limit).rev().find(|&i| blank(chars[i])) {
                Some(b) => b + 1,
                None => limit,
            }
        };
        rows.push(row(at));
        start = at;
        width = cols - indent;
    }
}

/// A shown row of the tool: a row of the output or a part of it when
/// wrapped, with the row's index among the tool's rows (`source`), and the
/// chars of the row it shows (`span`) after `pad` blanks.
struct Piece {
    kind: RunLineKind,
    text: SharedString,
    source: usize,
    pad: usize,
    span: Range<usize>,
    note: Option<bool>,
}

/// Whether `row` opens a block (a gap above it when it is not the first
/// row): a command line (a chain's next step, a debug session's adapter)
/// or the chain's end row, which stands where the next block would have.
fn block_starts(row: &Row) -> bool {
    row.kind == RunLineKind::Command || row.note.is_some()
}

/// One row of a wrapped line: the blanks it starts with, the chars of the
/// line it shows after them, and those chars as bytes.
type WrapSpan = (usize, Range<usize>, Range<usize>);

/// A native tab at a fractional glyph advance can disappear. Measure, link
/// and draw the same expanded text, keeping the process output untouched.
pub(crate) fn expanded_output(text: &str) -> Option<SharedString> {
    text.contains('\t')
        .then(|| crate::editor::expanded_text(text).into())
}

struct LineLayout {
    text: SharedString,
    spans: Vec<WrapSpan>,
}

/// Keep only the source for lines that need neither expansion nor wrapping.
/// A run may print hundreds of thousands of them.
#[derive(Default)]
struct Wraps {
    cols: usize,
    rows: Vec<(SharedString, Option<Box<LineLayout>>)>,
}

impl Wraps {
    /// Reads `rows` at `cols` columns (`None`: before the first layout
    /// nothing wraps), those that are the same as before not again.
    fn read(&mut self, rows: &[Row], cols: Option<usize>) {
        let cols = cols.unwrap_or(usize::MAX);
        if self.cols != cols {
            self.cols = cols;
            self.rows.clear();
        }
        self.rows.truncate(rows.len());
        for (ix, row) in rows.iter().enumerate() {
            // The same text kept (a clone shares it), without comparing it.
            let same = self.rows.get(ix).is_some_and(|(text, _)| {
                std::ptr::eq(text.as_ptr(), row.text.as_ptr()) && text.len() == row.text.len()
            });
            if same {
                continue;
            }
            let entry = (row.text.clone(), Self::layout(row, cols));
            match self.rows.get_mut(ix) {
                Some(at) => *at = entry,
                None => self.rows.push(entry),
            }
        }
    }

    fn layout(row: &Row, cols: usize) -> Option<Box<LineLayout>> {
        let expanded = expanded_output(&row.text);
        let text = expanded.as_ref().unwrap_or(&row.text);
        let whole = row.kind == RunLineKind::Command || row.fix.is_some();
        // A text has no more chars than bytes.
        if whole || text.len() <= cols || text.chars().count() <= cols {
            return expanded.map(|text| {
                Box::new(LineLayout {
                    text,
                    spans: Vec::new(),
                })
            });
        }
        let mut at = 0;
        let mut rest = text.char_indices().map(|(byte, _)| byte);
        let mut next = rest.next();
        // The spans follow one another: the text is walked once.
        let mut byte = |to: usize| {
            while at < to {
                next = rest.next();
                at += 1;
            }
            next.unwrap_or(text.len())
        };
        let spans = wrap_spans(text, cols)
            .into_iter()
            .map(|(pad, span)| {
                let bytes = byte(span.start)..byte(span.end);
                (pad, span, bytes)
            })
            .collect();
        Some(Box::new(LineLayout {
            text: text.clone(),
            spans,
        }))
    }

    fn text(&self, ix: usize) -> &SharedString {
        let (source, layout) = &self.rows[ix];
        layout.as_ref().map_or(source, |l| &l.text)
    }

    fn spans(&self, ix: usize) -> &[WrapSpan] {
        self.rows[ix].1.as_ref().map_or(&[], |l| &l.spans)
    }

    /// The lines row `ix` takes.
    fn lines(&self, ix: usize) -> usize {
        self.spans(ix).len().max(1)
    }

    /// The `lines` of row `ix`, wrapped where it does not fit.
    fn pieces(&self, ix: usize, row: &Row, lines: Range<usize>) -> Vec<Piece> {
        let piece = |text: SharedString, pad: usize, span: Range<usize>| Piece {
            kind: row.kind,
            text,
            source: ix,
            pad,
            span,
            note: row.note,
        };
        let text = self.text(ix);
        let spans = self.spans(ix);
        if spans.is_empty() {
            return vec![piece(text.clone(), 0, 0..text.chars().count())];
        }
        spans[lines.start.min(spans.len())..lines.end.min(spans.len())]
            .iter()
            .map(|(pad, span, bytes)| {
                let text = format!("{}{}", " ".repeat(*pad), &text[bytes.clone()]);
                piece(text.into(), *pad, span.clone())
            })
            .collect()
    }
}

/// A row with something in view: whether the gap over it is, and which of
/// its lines are.
#[derive(Debug, PartialEq)]
struct InView {
    row: usize,
    gap: bool,
    lines: Range<usize>,
}

/// What of `rows` (each the gap over it and its lines, a line `line` high)
/// lies between `from` and `to`, with the heights before and after it: the
/// rest needs room, and no elements.
fn in_view(
    rows: impl Iterator<Item = (f64, usize)>,
    line: f64,
    from: f64,
    to: f64,
) -> (f64, Vec<InView>, f64) {
    let (mut y, mut before, mut end) = (0., 0., 0.);
    let mut shown: Vec<InView> = Vec::new();
    for (row, (gap, lines)) in rows.enumerate() {
        let top = y + gap;
        let bottom = top + lines as f64 * line;
        if bottom > from && y < to {
            let first = (((from - top) / line).floor().max(0.) as usize).min(lines);
            let last = (((to - top) / line).ceil().max(0.) as usize).clamp(first, lines);
            let gap = gap > 0. && top > from;
            if shown.is_empty() {
                before = if gap { y } else { top + first as f64 * line };
            }
            end = top + last as f64 * line;
            shown.push(InView {
                row,
                gap,
                lines: first..last,
            });
        }
        y = bottom;
    }
    (before, shown, y - end)
}

/// The parts of `links` (chars of a whole row) on a piece showing the
/// row's chars `span` after `pad` blanks: each as the piece's own chars
/// and the link's index, in order.
pub(crate) fn link_parts(
    links: &[Link],
    pad: usize,
    span: &Range<usize>,
) -> Vec<(Range<usize>, usize)> {
    links
        .iter()
        .enumerate()
        .filter_map(|(ix, link)| {
            let start = link.range.start.max(span.start);
            let end = link.range.end.min(span.end);
            (start < end).then(|| (pad + start - span.start..pad + end - span.start, ix))
        })
        .collect()
}

/// Whether a command line of `text` is cut by a row of `cols` columns
/// (unknown before the first layout: not cut). Fleet's run tab cuts a
/// command line at its width with no ellipsis (`docs/fleet-probe.md`, the
/// run tab: "command lines cut, not wrapped"), and so does WEEP's; the cut
/// row says the whole line in a tooltip.
fn command_cut(text: &str, cols: Option<usize>) -> bool {
    cols.is_some_and(|cols| text.chars().count() > cols)
}

/// The tui skin's buttons at the head row's end, and a button's cells
/// (`skin::button`: `[ label ]`).
const HEAD_BUTTONS: [&str; 2] = ["▶ Rerun", "■ Stop"];

fn button_cols(label: &str) -> usize {
    label.chars().count() + 4
}

/// The columns of `width` px at `advance` px a column, half a pixel of
/// slack for layout's snapping to device pixels; `None` before the first
/// layout.
fn wrap_cols(width: f32, advance: f32) -> Option<usize> {
    (width > 0. && advance > 0.).then(|| (((width + 0.5) / advance).floor() as usize).max(1))
}

fn step_failed(end: StepEnd) -> bool {
    !matches!(end, StepEnd::Exited(0) | StepEnd::Stopped)
}

struct RunHeader {
    height: f32,
    buttons_width: f32,
    command_width: f32,
    inline: bool,
}

impl RunHeader {
    fn fit(width: f32, height: f32, line: f32, running: bool, m: &Metrics) -> Self {
        let buttons_width = m.run_tool_button * if running { 2. } else { 1. };
        let command_width = width - 2. * m.run_tool_pad_x - m.run_tool_button_right - buttons_width;
        let head = (m.run_tool_command_top + line).max(m.run_tool_button_top + m.run_tool_button);
        Self {
            height: head,
            buttons_width,
            command_width: command_width.max(0.),
            inline: height < head.max(m.run_tool_command_top + line + m.run_tool_output_gap) + line,
        }
    }

    fn gap_before(&self, rows: &[Row], ix: usize, line: f32, block: f32, m: &Metrics) -> f32 {
        if ix == 0 {
            return 0.;
        }
        let after_command = rows[ix - 1].kind == RunLineKind::Command;
        let gap = if block_starts(&rows[ix]) {
            block
        } else if after_command {
            m.run_tool_output_gap
        } else {
            0.
        };
        if ix == 1 && after_command {
            (m.run_tool_command_top + line + gap - self.height).max(0.)
        } else {
            gap
        }
    }
}

impl Render for RunView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if Skin::current(cx) == Skin::Tui {
            return self.render_tui(cx);
        }
        let tool = cx.entity();
        gpui::container_query(move |size, window, cx| {
            tool.update(cx, |this, cx| this.render_fleet(size, window, cx))
        })
        .size_full()
        .into_any_element()
    }
}

impl RunView {
    fn render_fleet(
        &mut self,
        size: gpui::Size<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let (font_size, line_height) = m.terminal_text(&cx.global::<AppSettings>().settings);
        let running = self.running(cx);
        let rows = self.rows(cx);
        let width = f32::from(size.width);
        let head = RunHeader::fit(width, size.height.into(), line_height, running, &m);
        let command = rows.first().filter(|row| row.kind == RunLineKind::Command);
        let first = usize::from(command.is_some());
        let cell = |id: &'static str| {
            div()
                .id(id)
                .size(px(m.run_tool_button))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(m.button_radius))
                .cursor_pointer()
                .hover(|s| s.bg(theme.ghost_hovered))
        };
        // Batch 13: while the process runs, Stop (`icon.background.red`) and
        // Rerun share one 56 x 28 box at batch 11's place; Rerun alone after.
        let buttons = div()
            .flex_shrink_0()
            .mt(px(m.run_tool_button_top))
            .w(px(head.buttons_width))
            .h(px(m.run_tool_button))
            .flex()
            .rounded(px(m.button_radius))
            .border_1()
            .border_color(theme.popup_border)
            .bg(theme.popup_bg)
            .when(running, |d| {
                d.child(
                    cell("run-stop")
                        .tooltip(Tooltip::text("Stop"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.stop(cx);
                            cx.notify();
                        }))
                        .child(icon("expui/run/stop", m.icon_size, theme.icon_red)),
                )
            })
            .child(
                cell("run-button")
                    .tooltip(Tooltip::text("Rerun"))
                    .on_click(cx.listener(|this, _, _, cx| this.restart(cx)))
                    .child(icon("expui/run/rerun", m.icon_size, theme.icon_primary)),
            );
        // The wrap width: the body inside its padding, in the mono font's
        // columns (batch 13: 512 px on a 528 island, 65 columns of 7.8).
        let font = gpui::font(theme.mono_font.clone());
        let advance = {
            let text = cx.text_system();
            let id = text.resolve_font(&font);
            text.advance(id, px(font_size), 'W')
                .map(|s| f32::from(s.width))
                .unwrap_or(font_size * 0.6)
        };
        let cols = wrap_cols(width - 2. * m.run_tool_pad_x, advance);
        let header = div()
            .flex()
            .flex_shrink_0()
            .h(px(head.height))
            .overflow_hidden()
            .when(!head.inline, |d| d.pl(px(m.run_tool_pad_x)))
            .gap(px(m.run_tool_pad_x))
            .child(
                div()
                    .id("run-command-head")
                    .w(px(head.command_width))
                    .mt(px(m.run_tool_command_top))
                    .h(px(line_height))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(theme.text_secondary)
                    .when_some(command, |d, row| {
                        let text = crate::label::single_line(row.text.clone());
                        let mut run = window.text_style().to_run(text.len());
                        run.font = font.clone();
                        let width = window
                            .text_system()
                            .shape_line(text.clone(), px(font_size), &[run], None)
                            .width;
                        d.when(width > px(head.command_width), |d| {
                            d.tooltip(Tooltip::text(row.text.clone()))
                        })
                        .child(crate::label::fitted(text).ellipsis(""))
                    }),
            )
            .child(buttons);
        // Only the lines in view are elements, with room for the rest over
        // and under them: a run may print hundreds of thousands.
        let follow = self.wraps.rows.is_empty()
            || self.scroll.max_offset().y + self.scroll.offset().y <= px(1.);
        self.wraps.read(&rows, cols);
        let block = if self.debug.is_some() {
            m.run_tool_block_gap
        } else {
            m.run_tool_step_gap
        };
        let gap = |ix| head.gap_before(&rows, ix, line_height, block, &m);
        let heights = || (first..rows.len()).map(|ix| (f64::from(gap(ix)), self.wraps.lines(ix)));
        let line = f64::from(line_height);
        let total: f64 = heights().map(|(gap, n)| gap + n as f64 * line).sum();
        let view = f64::from(f32::from(size.height).max(line_height));
        let inline = if head.inline { head.height } else { 0. };
        let end = total - view / 2.;
        let from = if follow {
            self.scroll.scroll_to_bottom();
            end
        } else {
            f64::from(-f32::from(self.scroll.offset().y) - inline).min(end)
        };
        let (before, shown, after) = in_view(heights(), line, from - view, from + 2. * view);
        let room = |height: f64| {
            div()
                .h(px(height as f32))
                .flex_shrink_0()
                .into_any_element()
        };
        let mut body = Vec::new();
        let pinned = if head.inline {
            body.push(header.into_any_element());
            None
        } else {
            Some(header)
        };
        body.push(room(before));
        for part in shown {
            let ix = first + part.row;
            let row = &rows[ix];
            if part.gap {
                body.push(room(f64::from(gap(ix))));
            }
            if part.lines.is_empty() {
                continue;
            }
            // M9: a fix's row, cut at the padding, a click applying it.
            if let Some(fix) = row.fix {
                body.push(
                    self.fix_row(fix, row.text.clone(), &theme, cx)
                        .w_full()
                        .into_any_element(),
                );
                continue;
            }
            self.read_links(ix, row);
            let command = row.kind == RunLineKind::Command;
            let color = Self::row_color(row.kind, row.note, &theme);
            // A command line longer than the body shows whole in a tooltip.
            let whole = (command && command_cut(&row.text, cols)).then(|| row.text.clone());
            // Each row cut at the body's right padding.
            for piece in self.wraps.pieces(ix, row, part.lines) {
                let line = self
                    .line_element(&piece, &theme, cx)
                    .flex_shrink_0()
                    .w_full()
                    .h(px(line_height))
                    .overflow_hidden()
                    .text_color(color)
                    .whitespace_nowrap();
                body.push(match whole.clone() {
                    Some(whole) => line
                        .id(ElementId::NamedInteger("run-command".into(), ix as u64))
                        .tooltip(Tooltip::text(whole))
                        .into_any_element(),
                    None => line.into_any_element(),
                });
            }
        }
        body.push(room(after));
        if !running {
            let (status, color) = self.status(running, &theme, cx);
            if !status.is_empty() {
                body.push(
                    div()
                        .flex_shrink_0()
                        .h(px(line_height))
                        .text_color(color)
                        .child(crate::label::fitted(status))
                        .into_any_element(),
                );
            }
        }
        let scroll = crate::list::scroll_handle(self.scroll.clone(), line_height);
        div()
            .id("run-tool")
            .key_context(crate::list::context("RunTool"))
            .track_focus(&self.focus_handle)
            .map(|d| crate::list::scroll_keys(d, None, scroll))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font(font)
            .text_size(px(font_size))
            .line_height(px(line_height))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.set_link_mods(event.modifiers.secondary(cx), cx)
            }))
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, cx| {
                this.set_link_mods(event.modifiers.secondary(cx), cx)
            }))
            .children(pinned)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("run-output")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .px(px(m.run_tool_pad_x))
                            .flex()
                            .flex_col()
                            .children(body),
                    )
                    .child(crate::scrollbar::scrollbar(
                        "run-scroll",
                        &self.scroll,
                        m.scrollbar_thumb,
                        &theme,
                        &m,
                    )),
            )
            .into_any_element()
    }

    /// M9: a fix's row in either skin: its text in [`RunView::fix_color`],
    /// clickable while the fix is offered.
    fn fix_row(
        &self,
        fix: usize,
        text: SharedString,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let offered = fix == OFFER
            || self
                .fixes
                .get(fix)
                .is_some_and(|f| f.state == FixState::Offered);
        let tooltip = if fix == OFFER {
            "Open in an editor tab"
        } else {
            "Apply the compiler's suggestion"
        };
        div()
            .id(ElementId::NamedInteger("run-fix".into(), fix as u64))
            .flex_shrink_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_color(self.fix_color(fix, theme))
            .child(text)
            .when(offered, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(theme.ghost_hovered))
                    .tooltip(Tooltip::text(tooltip))
                    .on_click(cx.listener(move |this, _, _, cx| this.request_fix(fix, cx)))
            })
    }

    /// The tool in the tui skin: row 1 is the command line in the secondary
    /// colour with `[ ▶ Rerun ] [ ■ Stop ]` at its right end, a rule with
    /// the state set in (`running`, `exit 0`), then the output on the grid.
    /// The scroll bars this view's lists set on its island's frame.
    pub fn tui_bars(&self) -> crate::skin::FrameBars {
        self.tui_bars.clone()
    }

    fn status(&self, running: bool, theme: &Theme, cx: &App) -> (String, Hsla) {
        use crate::debugger::SessionState;
        if running {
            return ("running".into(), theme.text_secondary);
        }
        let exited = |code: i64| {
            let color = if code == 0 {
                theme.text_positive
            } else {
                theme.text_dangerous
            };
            (format!("exit {code}"), color)
        };
        if let Some(session) = &self.debug {
            let session = session.read(cx);
            return match session.state {
                _ if session.stopped_by_user() => ("stopped".into(), theme.text_secondary),
                SessionState::Exited(Some(code)) => exited(code),
                _ if session.failed() => ("failed".into(), theme.text_dangerous),
                _ => ("finished".into(), theme.text_secondary),
            };
        }
        match self.end {
            Some(StepEnd::Exited(code)) => exited(i64::from(code)),
            Some(StepEnd::Stopped) => ("stopped".into(), theme.text_secondary),
            Some(StepEnd::Signal) => ("killed".into(), theme.text_dangerous),
            Some(StepEnd::NotStarted) => ("could not start".into(), theme.text_dangerous),
            None if self.job_failed() => ("failed".into(), theme.text_dangerous),
            None => (String::new(), theme.text_secondary),
        }
    }

    fn render_tui(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        self.tui_bars.clear();
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let cols = self.tui_grid.get().0;
        let running = self.running(cx);
        let (state, state_color) = self.status(running, &theme, cx);
        let gap = || div().w(px(cell.w)).flex_shrink_0();
        let rerun = skin::button("run-rerun", HEAD_BUTTONS[0], false, &theme, cell)
            .when(running, |d| d.text_color(theme.text_disabled))
            .on_click(cx.listener(|this, _, _, cx| this.restart(cx)));
        let stop = skin::button("run-stop", HEAD_BUTTONS[1], false, &theme, cell)
            .when(!running, |d| d.text_color(theme.text_disabled))
            .on_click(cx.listener(|this, _, _, cx| {
                this.stop(cx);
                cx.notify();
            }));
        // The first command line heads the tool; the rest of the rows (a
        // debug session's further command lines among them) run under the rule.
        let rows_all = self.rows(cx);
        // The first command line is in the head row, not below.
        let headed = rows_all
            .first()
            .is_some_and(|r| r.kind == RunLineKind::Command);
        let command_text = match headed {
            true => rows_all[0].text.clone(),
            false => SharedString::default(),
        };
        // The head row's room: the grid less a cell and a button, twice.
        let head_cols = cols.saturating_sub(HEAD_BUTTONS.iter().map(|b| button_cols(b) + 1).sum());
        let head_whole = command_cut(&command_text, (cols > 0).then_some(head_cols))
            .then(|| command_text.clone());
        let command = div()
            .h(px(cell.h))
            .flex_shrink_0()
            .flex()
            .whitespace_nowrap()
            .child(
                div()
                    .id("run-command-head")
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_color(theme.text_secondary)
                    .when_some(head_whole, |d, whole| d.tooltip(Tooltip::text(whole)))
                    .child(command_text),
            )
            .child(gap())
            .child(rerun)
            .child(gap())
            .child(stop);
        // The output in whole rows under the command line and the rule.
        // Output wrapped on the grid's columns with the hanging indent, as
        // the Fleet skin wraps it; command lines cut at the frame.
        // Each piece keeps its row's index among all the rows, for the links.
        // A blank row opens each further block (a chain's next step, a
        // debug session's adapter) and the chain's end row: the tui form of
        // the Fleet skin's gap.
        // Only the rows in view are made: a run may print hundreds of
        // thousands.
        self.wraps.read(&rows_all, (cols > 0).then_some(cols));
        let heights = || {
            rows_all.iter().enumerate().map(|(ix, row)| {
                if ix == 0 && headed {
                    return (0., 0);
                }
                let gap = if block_starts(row) && ix > 0 { 1. } else { 0. };
                (gap, self.wraps.lines(ix))
            })
        };
        let visible = self.tui_grid.get().1.saturating_sub(2);
        let total: usize = heights().map(|(gap, n)| gap as usize + n).sum();
        self.tui_scroll.top = self.tui_scroll.top.min(total.saturating_sub(visible));
        let top = self.tui_scroll.top;
        let (_, shown, _) = in_view(heights(), 1., top as f64, (top + visible) as f64);
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        for part in shown {
            let row = &rows_all[part.row];
            if part.gap {
                rows.push(div().h(px(cell.h)).flex_shrink_0().into_any_element());
            }
            if part.lines.is_empty() {
                continue;
            }
            if let Some(fix) = row.fix {
                rows.push(
                    self.fix_row(fix, row.text.clone(), &theme, cx)
                        .h(px(cell.h))
                        .into_any_element(),
                );
                continue;
            }
            self.read_links(part.row, row);
            for piece in self.wraps.pieces(part.row, row, part.lines) {
                let line = self
                    .line_element(&piece, &theme, cx)
                    .h(px(cell.h))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .text_color(Self::row_color(piece.kind, piece.note, &theme))
                    .whitespace_nowrap();
                // A further command line (a chain's step, a debug session's
                // adapter) cut at the frame: whole in a tooltip.
                let cut = piece.kind == RunLineKind::Command
                    && command_cut(&piece.text, (cols > 0).then_some(cols));
                rows.push(if cut {
                    line.id(ElementId::NamedInteger(
                        "run-command".into(),
                        piece.source as u64,
                    ))
                    .tooltip(Tooltip::text(piece.text.clone()))
                    .into_any_element()
                } else {
                    line.into_any_element()
                });
            }
        }
        let output = tui_list(
            "run-output",
            &cx.entity(),
            |this: &mut RunView| &mut this.tui_scroll,
            top,
            total,
            cols,
            visible,
            div().flex().flex_col().children(rows).into_any_element(),
            cell,
            &self.tui_bars,
        );
        let entity = cx.entity();
        div()
            .id("run-tool")
            .key_context(crate::list::context("RunTool"))
            .track_focus(&self.focus_handle)
            .map(|d| {
                crate::list::scroll_keys(d, None, move |mv, _, cx| {
                    entity.update(cx, |this, cx| {
                        let top = this.tui_scroll.top;
                        this.tui_scroll.top = crate::list::rows_scrolled(top, total, visible, mv);
                        cx.notify();
                    })
                })
            })
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font_family(theme.mono_font.clone())
            .text_size(px(cell.font_size))
            .line_height(px(cell.h))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.set_link_mods(event.modifiers.secondary(cx), cx)
            }))
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, cx| {
                this.set_link_mods(event.modifiers.secondary(cx), cx)
            }))
            .child(skin::measure(cell, &self.tui_grid))
            .child(command)
            .child(skin::section(
                cell,
                cols,
                if state.is_empty() {
                    Vec::new()
                } else {
                    vec![skin::title(state, state_color)]
                },
                theme.border,
                theme.island_background,
                m,
            ))
            .child(output)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopping_a_process_does_not_mark_its_tab_as_failed() {
        assert!(!step_failed(StepEnd::of(true, true, Some(1))));
        assert!(!step_failed(StepEnd::Exited(0)));
        assert!(step_failed(StepEnd::Exited(19)));
        assert!(step_failed(StepEnd::Signal));
        assert!(step_failed(StepEnd::NotStarted));
    }

    #[test]
    fn the_first_command_stops_before_the_buttons() {
        let m = Metrics::at(1.);
        let stopped = RunHeader::fit(200., 100., 22., false, &m);
        let running = RunHeader::fit(200., 100., 22., true, &m);
        assert_eq!(stopped.command_width, 140.);
        assert_eq!(running.command_width, 112.);
        assert_eq!(RunHeader::fit(80., 100., 22., true, &m).command_width, 0.);
    }

    #[test]
    fn the_header_leaves_a_line_of_output_or_scrolls_with_it() {
        let m = Metrics::at(1.);
        let row = |kind| Row {
            kind,
            text: "x".into(),
            fix: None,
            step: 0,
            note: None,
        };
        let command = row(RunLineKind::Command);
        let output = row(RunLineKind::Stdout);
        let rows = [command.clone(), output.clone(), command.clone(), output];
        let steps = [command.clone(), command];
        for line in [22., 36.] {
            let header = RunHeader::fit(200., 120., line, true, &m);
            assert!(!header.inline);
            assert!(header.height >= m.run_tool_button_top + m.run_tool_button);
            assert!(RunHeader::fit(200., 50., line, true, &m).inline);
            let minimum =
                (m.run_tool_command_top + line + m.run_tool_output_gap).max(header.height) + line;
            assert!(RunHeader::fit(200., minimum - 1., line, true, &m).inline);
            assert!(!RunHeader::fit(200., minimum, line, true, &m).inline);
            let gap = |rows: &[Row], ix| header.gap_before(rows, ix, line, m.run_tool_step_gap, &m);
            let bottom = m.run_tool_command_top + line;
            assert_eq!(
                header.height + gap(&rows, 1),
                bottom + m.run_tool_output_gap
            );
            assert_eq!(gap(&rows, 2), m.run_tool_step_gap);
            assert_eq!(gap(&rows, 3), m.run_tool_output_gap);
            assert_eq!(header.height + gap(&steps, 1), bottom + m.run_tool_step_gap);
        }
    }

    #[test]
    fn a_command_line_past_the_rows_columns_is_cut() {
        assert!(!command_cut("cargo test", Some(10)));
        assert!(command_cut("cargo tests", Some(10)));
        // Counted in chars; unknown before the first layout.
        assert!(!command_cut("gr\u{fc}\u{df}e", Some(5)));
        assert!(!command_cut("cargo test", None));
        // `[ ▶ Rerun ]` and `[ ■ Stop ]`.
        assert_eq!(HEAD_BUTTONS.map(button_cols), [11, 10]);
    }

    #[test]
    fn command_lines_and_the_end_row_open_blocks() {
        let row = |kind, note| Row {
            kind,
            text: "x".into(),
            fix: None,
            step: 0,
            note,
        };
        assert!(block_starts(&row(RunLineKind::Command, None)));
        assert!(block_starts(&row(RunLineKind::Stdout, Some(true))));
        assert!(block_starts(&row(RunLineKind::Stdout, Some(false))));
        assert!(!block_starts(&row(RunLineKind::Stdout, None)));
        assert!(!block_starts(&row(RunLineKind::Stderr, None)));
    }

    /// Batch 13's line on Fleet's 65-column body: the row ends at `in`, the
    /// blank that crossed the limit starts the next row after cargo's
    /// 4-blank indent, so `0.08s` sits at column 5.
    #[test]
    fn cargos_finished_line_wraps_as_fleet_wrapped_it() {
        let line = "    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.08s";
        let rows = wrap_hanging(line, 65);
        assert_eq!(
            rows,
            vec![
                "    Finished `dev` profile [unoptimized + debuginfo] target(s) in".to_string(),
                "     0.08s".to_string(),
            ]
        );
        assert_eq!(rows[1].find('0'), Some(5));
        // Wide enough: one row, untouched.
        assert_eq!(wrap_hanging(line, 71), vec![line.to_string()]);
    }

    #[test]
    fn rows_break_after_the_last_blank_and_keep_the_indent() {
        // No indent: the next row starts at column 0.
        assert_eq!(
            wrap_hanging("alpha beta gamma delta", 12),
            vec!["alpha beta ", "gamma delta"]
        );
        // Continuation rows are `cols - indent` wide after the indent.
        let rows = wrap_hanging("  aa bb cc dd ee ff", 8);
        assert_eq!(rows, vec!["  aa bb ", "  cc dd ", "  ee ff"]);
        assert!(rows.iter().all(|r| r.chars().count() <= 8));
        // A blank right at the limit starts the next row.
        assert_eq!(wrap_hanging("abcd efgh", 4), vec!["abcd", " efg", "h"]);
    }

    #[test]
    fn a_word_longer_than_the_row_is_cut_at_the_limit() {
        assert_eq!(
            wrap_hanging("0123456789abcdef", 6),
            vec!["012345", "6789ab", "cdef"]
        );
        // The first row's own indent is no place to break.
        assert_eq!(
            wrap_hanging("  0123456789", 6),
            vec!["  0123", "  4567", "  89"]
        );
    }

    #[test]
    fn an_indent_past_half_the_row_is_dropped() {
        assert_eq!(wrap_hanging("      abc def", 8), vec!["      ab", "c def"]);
        // One column: one char a row, never an empty one.
        assert_eq!(wrap_hanging("ab c", 1), vec!["a", "b", " ", "c"]);
        assert_eq!(wrap_hanging("", 10), vec![String::new()]);
    }

    #[test]
    fn a_link_wrapped_over_two_rows_is_a_part_on_each() {
        let link = |range: Range<usize>| Link {
            range,
            target: Target::Url(String::new()),
            kind: Kind::Underlined,
        };
        // "  --> src/main.rs:3:1 x" at 12 columns.
        let line = "  --> src/main.rs:3:1 x";
        let spans = wrap_spans(line, 12);
        assert_eq!(spans, vec![(0, 0..6), (2, 6..16), (2, 16..23)]);
        let links = [link(6..21)];
        assert_eq!(link_parts(&links, spans[0].0, &spans[0].1), vec![]);
        assert_eq!(
            link_parts(&links, spans[1].0, &spans[1].1),
            vec![(2..12, 0)]
        );
        assert_eq!(link_parts(&links, spans[2].0, &spans[2].1), vec![(2..7, 0)]);
        // Unwrapped: the link's own chars.
        assert_eq!(link_parts(&links, 0, &(0..23)), vec![(6..21, 0)]);
        let row = Row {
            kind: RunLineKind::Stdout,
            text: line.into(),
            fix: None,
            step: 0,
            note: None,
        };
        let mut wraps = Wraps::default();
        wraps.read(std::slice::from_ref(&row), Some(12));
        let shown: Vec<String> = wraps
            .pieces(0, &row, 0..wraps.lines(0))
            .iter()
            .map(|p| p.text.to_string())
            .collect();
        assert_eq!(shown, wrap_hanging(line, 12));
    }

    #[test]
    fn output_tabs_align_before_wrapping_and_leave_the_original_line_intact() {
        let mut row = Row {
            kind: RunLineKind::Stdout,
            text: "FAIL\tgeo\t1s".into(),
            fix: None,
            step: 0,
            note: None,
        };
        let mut wraps = Wraps::default();
        let mut shown = |row: &Row, cols| {
            wraps.read(std::slice::from_ref(row), Some(cols));
            wraps
                .pieces(0, row, 0..wraps.lines(0))
                .into_iter()
                .map(|p| p.text.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(&row, 80), ["FAIL    geo 1s"]);
        assert_eq!(shown(&row, 10), ["FAIL    ", "geo 1s"]);
        assert_eq!(row.text.as_str(), "FAIL\tgeo\t1s");
        row.text = "α\tb".into();
        assert_eq!(shown(&row, 10), ["α   b"]);
        row.text = "no tabs".into();
        assert_eq!(shown(&row, 10), ["no tabs"]);
        row.text = "abc\tpath".into();
        assert_eq!(shown(&row, 10), ["abc path"]);
        row.text = "FAIL\tsrc/main.rs:3".into();
        assert_eq!(shown(&row, 12), ["FAIL    ", "src/main.rs:", "3"]);
        assert_eq!(wraps.text(0).find("src/"), Some(8));
    }

    #[test]
    fn the_wraps_follow_the_rows_and_the_columns() {
        let row = |text: &str, kind| Row {
            kind,
            text: text.to_string().into(),
            fix: None,
            step: 0,
            note: None,
        };
        let mut rows = vec![
            row("a command line longer than the row", RunLineKind::Command),
            row(
                "gr\u{fc}\u{df}e \u{1f600} and more words",
                RunLineKind::Stdout,
            ),
            row("short", RunLineKind::Stderr),
        ];
        let mut wraps = Wraps::default();
        let shown = |wraps: &Wraps, rows: &[Row], ix: usize, lines: Range<usize>| {
            let pieces = wraps.pieces(ix, &rows[ix], lines);
            pieces
                .iter()
                .map(|p| p.text.to_string())
                .collect::<Vec<_>>()
        };
        // Before the first layout nothing wraps.
        wraps.read(&rows, None);
        assert_eq!([0, 1, 2].map(|ix| wraps.lines(ix)), [1, 1, 1]);
        wraps.read(&rows, Some(8));
        let whole = wrap_hanging(&rows[1].text, 8);
        assert!(whole.len() > 2);
        assert_eq!([0, 2].map(|ix| wraps.lines(ix)), [1, 1]);
        assert_eq!(shown(&wraps, &rows, 1, 0..wraps.lines(1)), whole);
        // A part of a row's lines alone.
        assert_eq!(shown(&wraps, &rows, 1, 1..2), whole[1..2]);
        // A changed row, more rows, fewer.
        rows[2] = row("now two rows", RunLineKind::Stdout);
        rows.push(row("x", RunLineKind::Stdout));
        wraps.read(&rows, Some(8));
        assert_eq!([2, 3].map(|ix| wraps.lines(ix)), [2, 1]);
        rows.truncate(1);
        wraps.read(&rows, Some(8));
        assert_eq!(wraps.rows.len(), 1);
    }

    #[test]
    fn only_the_lines_in_view_are_made() {
        // A command line, 3 rows under a gap of 5, a block of 100 lines
        // under one of 20; a line is 10 high.
        let rows = [(0., 1), (5., 1), (0., 1), (0., 1), (20., 100)];
        let view = |from, to| in_view(rows.into_iter(), 10., from, to);
        let part = |row, gap, lines| InView { row, gap, lines };
        // 10 + 35 + 20 + 1000 high.
        let (before, shown, after) = view(-50., 2000.);
        assert_eq!((before, after), (0., 0.));
        assert_eq!(shown.len(), 5);
        assert_eq!(shown[1], part(1, true, 0..1));
        assert_eq!(shown[4], part(4, true, 0..100));
        // Lines cut by an edge are in; the heights add up.
        let (before, shown, after) = view(27., 95.);
        assert_eq!(before, 25.);
        assert_eq!(
            shown,
            [
                part(2, false, 0..1),
                part(3, false, 0..1),
                part(4, true, 0..3)
            ]
        );
        assert_eq!(before + 10. + 10. + 20. + 30. + after, 1065.);
        // Inside one long row.
        let (before, shown, after) = view(500., 520.);
        assert_eq!(shown, [part(4, false, 43..46)]);
        assert_eq!((before, after), (495., 540.));
        // Past the end, and no rows at all.
        assert_eq!(view(5000., 5100.).1, []);
        assert_eq!(in_view(std::iter::empty(), 10., 0., 100.), (0., vec![], 0.));

        // The tui skin's cells: exactly the rows asked for.
        let cells = [(0., 0), (0., 2), (1., 1), (0., 4)];
        let count = |from: usize, to: usize| -> usize {
            let (_, shown, _) = in_view(cells.into_iter(), 1., from as f64, to as f64);
            let lines = |p: &InView| usize::from(p.gap) + p.lines.len();
            shown.iter().map(lines).sum()
        };
        for from in 0..8 {
            for to in from..9 {
                assert_eq!(count(from, to), to.min(8) - from, "{from}..{to}");
            }
        }
    }

    #[test]
    fn the_wrap_width_in_columns() {
        // Batch 13: 512 px of body at 7.8 a column.
        assert_eq!(wrap_cols(512., 7.8), Some(65));
        // Half a pixel short of a column still counts it.
        assert_eq!(wrap_cols(7.8 * 10. - 0.4, 7.8), Some(10));
        assert_eq!(wrap_cols(0., 7.8), None);
        assert_eq!(wrap_cols(-16., 7.8), None);
    }
}
