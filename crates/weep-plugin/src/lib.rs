//! The pack host (`docs/plugins.md`, step 3; no gpui): a pack's
//! WebAssembly component on wasmtime, built against `wit/pack.wit`
//! (`weep:pack@0.1.0`). No WASI: the component reaches only the world's
//! imports, each behind the capability its manifest asked for
//! ([`Capabilities`]).
//!
//! - [`PackHost`] holds the engine, the epoch ticker and the compiled-form
//!   cache (a folder the caller gives; nothing is written without one).
//! - [`Pack`] is one loaded pack: its actions, its test runners' readers,
//!   its build tool's project, its manifest help. Each call has a time
//!   budget; a call that runs over or traps is reported once and the
//!   instance is started again.
//! - What an action changes is made only when it returns `ok`
//!   ([`Outcome`]).
//! - [`seams`] puts a pack's test runners, build tool and manifest help
//!   behind the native tools' seams, by `<pack-id>:<name>`.
//!
//! Scoria's `scoria-plugin` is the model: the same engine settings,
//! budgets and cache. The manifest's types ([`Capabilities`], the id rule
//! [`valid_id`], the parts [`CodePart`]) are `weep-pack`'s, re-exported.

mod confine;
mod host;
mod process;
pub mod seams;
pub mod shown;

pub use confine::{confine, inside};
pub use process::{plain_resolver, Resolver, Wake};
pub use weep_pack::{valid_id, Capabilities, CodePart};

use host::{Call, Host, Kind};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::Duration;
use wasmtime::component::{Component, HasSelf, InstancePre, Linker, ResourceAny};
use wasmtime::{Config, Engine, Store};

/// The world's bindings.
mod bindings {
    wasmtime::component::bindgen!({
        world: "pack",
        path: "wit",
        additional_derives: [PartialEq],
    });
}

use bindings::exports::weep::pack0_1_0::{actions, build_tool, manifest_help, test_runner};
use bindings::exports::weep::pack0_2_0::{code_vision, goto, settings_page, status, tool};

/// The world's shapes, as the guest hands them back.
pub mod world {
    pub use super::bindings::exports::weep::pack0_1_0::build_tool::{
        Action as NodeAction, ActionKind, Check, Icon, Node as FlatNode,
    };
    pub use super::bindings::exports::weep::pack0_1_0::manifest_help::{
        Completion, Finding, Fix, Hint, Item, Severity, SurveyResult as Survey,
    };
    pub use super::bindings::exports::weep::pack0_1_0::test_runner::{
        Assertion, Bench, Comparison, Discovered, Failed, Failure, Finished, Location, Outcome,
        Output, Suite, SuiteFinished, SuiteInfo, SuiteStarted, Summary, Test, TestEvent, Text,
    };
    pub use super::bindings::weep::pack0_1_0::types::{Edit, Range, Stream};
}

/// The newest world this host speaks: `weep:pack@0.2.0`, which holds
/// 0.1.0's interfaces unchanged and adds what a pack shows (step 5).
pub const WORLD: &str = "weep:pack@0.2.0";
/// Every world this host speaks, for `weep_pack::load`: a pack naming
/// another is refused with the list. A 0.1.0 component imports and
/// exports only 0.1.0's interfaces, which the linker has, so it loads as
/// it did.
pub const WORLDS: &[&str] = &["weep:pack@0.1.0", WORLD];

/// The time between two of the engine's epochs.
const EPOCH_TICK: Duration = Duration::from_millis(5);
/// A check's budget, in epochs (some 10 ms).
const CHECK_EPOCHS: u64 = 2;
/// Every other call's budget, in epochs (some 100 ms). Epochs are counted,
/// not wall-clock time: scheduling adds jitter.
const CALL_EPOCHS: u64 = 20;
/// The largest component the host loads.
const MAX_COMPONENT: usize = 32 * 1024 * 1024;
/// Compiled components the cache keeps; the oldest go first.
const MAX_CACHED: usize = 64;
/// How many actions, dialects and rows a pack may hand back.
const MAX_ACTIONS: usize = 256;
const MAX_NODES: usize = 100_000;

/// A document an editor holds: its path and its text, saved or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub path: PathBuf,
    pub text: String,
}

/// What a call runs against.
#[derive(Clone, Debug, Default)]
pub struct Context {
    /// The document the call is about (the active one).
    pub document: Option<Document>,
    /// The other documents open in editors: a pack reads them as their
    /// editors hold them, and a write to one comes back as an editor's
    /// change ([`Outcome::open_writes`]).
    pub open: Vec<Document>,
    /// The key of the row, item or entry whose action runs
    /// (`shown.chosen`).
    pub chosen: Option<String>,
    /// The pack's own settings, by their key after `<pack-id>.`, as
    /// `settings.get` reads them ([`shown::values`]).
    pub settings: Vec<(String, serde_json::Value)>,
}

/// An edit of the call's document, in chars of its text before any edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: std::ops::Range<usize>,
    pub text: String,
}

/// What an action did, once it returned `ok`.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// Edits of the call's document, sorted and apart: the app makes them
    /// one undo step.
    pub edits: Vec<Edit>,
    /// New text for documents open in editors, for those editors to make.
    pub open_writes: Vec<(PathBuf, String)>,
    /// Files written: in the workspace, and in the pack's data folder.
    pub written: Vec<PathBuf>,
    /// The pack's messages for the user.
    pub notices: Vec<String>,
    /// Writes that could not be made: the file changed meanwhile, or the
    /// write failed.
    pub errors: Vec<String>,
}

/// An action as the app lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    /// `<pack>:<action>`.
    pub id: String,
    pub name: String,
    pub has_check: bool,
    /// The action's id within the pack.
    pub guest_id: String,
}

/// A row of a build tool's project, as weep-cargo's `build::Node`.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub note: String,
    pub icon: Option<world::Icon>,
    pub tip: Option<String>,
    pub file: Option<PathBuf>,
    pub actions: Vec<world::NodeAction>,
    pub check: Option<world::Check>,
    pub children: Vec<Node>,
}

/// Everything a pack's instance runs with.
#[derive(Clone)]
pub struct Setup {
    /// The pack's id: its actions are `<id>:<action>`.
    pub id: String,
    pub capabilities: Capabilities,
    /// The workspace's roots, for `readWorkspace`, `writeWorkspace` and a
    /// process's folder.
    pub roots: Vec<PathBuf>,
    /// The pack's own data folder, for `data`.
    pub data_dir: Option<PathBuf>,
    /// How a program the manifest names becomes a command.
    pub resolver: Arc<Resolver>,
    /// Called when a process has news; the app then calls [`Pack::pump`].
    pub wake: Option<Arc<Wake>>,
    /// A process's time limit.
    pub process_timeout: Duration,
}

impl Setup {
    /// A pack with no capabilities, no roots, programs started as named.
    pub fn new(id: &str) -> Setup {
        Setup {
            id: id.to_string(),
            capabilities: Capabilities::default(),
            roots: Vec::new(),
            data_dir: None,
            resolver: plain_resolver(),
            wake: None,
            process_timeout: Duration::from_secs(600),
        }
    }
}

/// One ticker per host, shared by its packs: dropping the last stops it.
struct EpochTicker {
    stop: mpsc::Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl EpochTicker {
    fn start(engine: &Engine) -> Result<Self, String> {
        let (stop, receive) = mpsc::channel();
        let engine = engine.clone();
        let thread = std::thread::Builder::new()
            .name("weep-plugin-epoch".into())
            .spawn(move || {
                while let Err(mpsc::RecvTimeoutError::Timeout) = receive.recv_timeout(EPOCH_TICK) {
                    engine.increment_epoch();
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for EpochTicker {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The engine every pack runs on.
pub struct PackHost {
    engine: Engine,
    cache: Option<PathBuf>,
    ticker: Arc<EpochTicker>,
}

impl PackHost {
    /// A host keeping compiled components in `cache`, a folder of WEEP's
    /// own (never the home folder by default); `None` compiles each time.
    pub fn new(cache: Option<PathBuf>) -> Result<PackHost, String> {
        let mut config = Config::new();
        config.epoch_interruption(true);
        let engine = Engine::new(&config).map_err(|e| e.to_string())?;
        let ticker = Arc::new(EpochTicker::start(&engine)?);
        Ok(PackHost {
            engine,
            cache,
            ticker,
        })
    }

    /// Loads the component in `bytes` and asks for its actions and test
    /// runners.
    pub fn load(&self, bytes: &[u8], setup: Setup) -> Result<Pack, String> {
        if !valid_id(&setup.id) {
            return Err(format!("{:?} is not a pack id", setup.id));
        }
        setup.capabilities.check()?;
        if bytes.len() > MAX_COMPONENT {
            return Err("the component is larger than 32 MiB".into());
        }
        let (component, from_cache) = compile(&self.engine, bytes, self.cache.as_deref())?;
        let mut linker = Linker::<Host>::new(&self.engine);
        bindings::Pack::add_to_linker::<Host, HasSelf<Host>>(&mut linker, |host| host)
            .map_err(|e| e.to_string())?;
        let pre = linker
            .instantiate_pre(&component)
            .map_err(|e| format!("the component asks for what WEEP does not give: {e}"))?;
        let indices = Indices {
            actions: actions::GuestIndices::new(&pre).ok(),
            tests: test_runner::GuestIndices::new(&pre).ok(),
            build: build_tool::GuestIndices::new(&pre).ok(),
            help: manifest_help::GuestIndices::new(&pre).ok(),
            tool: tool::GuestIndices::new(&pre).ok(),
            status: status::GuestIndices::new(&pre).ok(),
            settings: settings_page::GuestIndices::new(&pre).ok(),
            vision: code_vision::GuestIndices::new(&pre).ok(),
            goto: goto::GuestIndices::new(&pre).ok(),
        };
        let (store, exports) = instantiate(&self.engine, &pre, &indices, &setup)?;
        let mut pack = Pack {
            setup,
            pre,
            indices,
            store,
            exports,
            actions: Vec::new(),
            dialects: Vec::new(),
            tools: Vec::new(),
            guest_actions: Vec::new(),
            from_cache,
            restarts: 0,
            generation: 0,
            _ticker: self.ticker.clone(),
        };
        pack.list()?;
        Ok(pack)
    }
}

struct Indices {
    actions: Option<actions::GuestIndices>,
    tests: Option<test_runner::GuestIndices>,
    build: Option<build_tool::GuestIndices>,
    help: Option<manifest_help::GuestIndices>,
    tool: Option<tool::GuestIndices>,
    status: Option<status::GuestIndices>,
    settings: Option<settings_page::GuestIndices>,
    vision: Option<code_vision::GuestIndices>,
    goto: Option<goto::GuestIndices>,
}

/// The exports a pack's instance has.
struct Exports {
    actions: Option<actions::Guest>,
    tests: Option<test_runner::Guest>,
    build: Option<build_tool::Guest>,
    help: Option<manifest_help::Guest>,
    tool: Option<tool::Guest>,
    status: Option<status::Guest>,
    settings: Option<settings_page::Guest>,
    vision: Option<code_vision::Guest>,
    goto: Option<goto::Guest>,
}

/// A store and an instance, new: what loading makes and what a trap is
/// answered with, since an instance that trapped cannot be entered again.
fn instantiate(
    engine: &Engine,
    pre: &InstancePre<Host>,
    indices: &Indices,
    setup: &Setup,
) -> Result<(Store<Host>, Exports), String> {
    let mut store = Store::new(engine, Host::new(setup));
    store.limiter(|host| &mut host.limits);
    store.epoch_deadline_trap();
    store.set_epoch_deadline(CALL_EPOCHS);
    let instance = pre.instantiate(&mut store).map_err(|e| e.to_string())?;
    let load = |e: &str| format!("the component's {e} cannot be loaded");
    let exports = Exports {
        actions: match &indices.actions {
            Some(i) => Some(i.load(&mut store, &instance).map_err(|_| load("actions"))?),
            None => None,
        },
        tests: match &indices.tests {
            Some(i) => Some(
                i.load(&mut store, &instance)
                    .map_err(|_| load("test runner"))?,
            ),
            None => None,
        },
        build: match &indices.build {
            Some(i) => Some(
                i.load(&mut store, &instance)
                    .map_err(|_| load("build tool"))?,
            ),
            None => None,
        },
        help: match &indices.help {
            Some(i) => Some(
                i.load(&mut store, &instance)
                    .map_err(|_| load("manifest help"))?,
            ),
            None => None,
        },
        tool: match &indices.tool {
            Some(i) => Some(i.load(&mut store, &instance).map_err(|_| load("tool"))?),
            None => None,
        },
        status: match &indices.status {
            Some(i) => Some(i.load(&mut store, &instance).map_err(|_| load("status"))?),
            None => None,
        },
        settings: match &indices.settings {
            Some(i) => Some(
                i.load(&mut store, &instance)
                    .map_err(|_| load("settings page"))?,
            ),
            None => None,
        },
        vision: match &indices.vision {
            Some(i) => Some(
                i.load(&mut store, &instance)
                    .map_err(|_| load("code vision"))?,
            ),
            None => None,
        },
        goto: match &indices.goto {
            Some(i) => Some(i.load(&mut store, &instance).map_err(|_| load("goto"))?),
            None => None,
        },
    };
    Ok((store, exports))
}

/// What a call that did not come back says.
fn failure(error: &wasmtime::Error) -> String {
    match error.downcast_ref::<wasmtime::Trap>() {
        Some(wasmtime::Trap::Interrupt) => "the pack ran past its time limit".into(),
        Some(trap) => format!("the pack stopped: {trap}"),
        None => format!("the pack stopped: {}", error.root_cause()),
    }
}

/// A test runner's reader, made by [`Pack::reader`]. It lasts as long as
/// the instance that made it: after a restart it is gone.
pub struct Reader {
    resource: ResourceAny,
    generation: u32,
}

/// A loaded pack.
pub struct Pack {
    setup: Setup,
    pre: InstancePre<Host>,
    indices: Indices,
    store: Store<Host>,
    exports: Exports,
    actions: Vec<Action>,
    dialects: Vec<String>,
    tools: Vec<shown::ToolInfo>,
    /// Its actions' ids in the pack, for what a row may run.
    guest_actions: Vec<String>,
    from_cache: bool,
    restarts: u32,
    /// Counts the instances: a reader of an older one is refused.
    generation: u32,
    _ticker: Arc<EpochTicker>,
}

impl Pack {
    pub fn id(&self) -> &str {
        &self.setup.id
    }

    /// Whether its compiled form came from the cache.
    pub fn from_cache(&self) -> bool {
        self.from_cache
    }

    /// How many times its instance was started again.
    pub fn restarts(&self) -> u32 {
        self.restarts
    }

    pub fn actions(&self) -> &[Action] {
        &self.actions
    }

    /// The test runners it reads, by the language table's names.
    pub fn dialects(&self) -> &[String] {
        &self.dialects
    }

    pub fn has_build_tool(&self) -> bool {
        self.exports.build.is_some()
    }

    pub fn has_manifest_help(&self) -> bool {
        self.exports.help.is_some()
    }

    /// The parts its component exports, to compare with the manifest's
    /// `parts` (`weep_pack::part_problems`).
    pub fn parts(&self) -> Vec<CodePart> {
        let e = &self.exports;
        [
            (e.actions.is_some(), CodePart::Actions),
            (e.tests.is_some(), CodePart::TestRunner),
            (e.build.is_some(), CodePart::BuildTool),
            (e.help.is_some(), CodePart::ManifestHelp),
            (e.tool.is_some(), CodePart::Tool),
            (e.status.is_some(), CodePart::Status),
            (e.settings.is_some(), CodePart::Settings),
            (e.vision.is_some(), CodePart::CodeVision),
            (e.goto.is_some(), CodePart::Goto),
        ]
        .into_iter()
        .filter_map(|(has, part)| has.then_some(part))
        .collect()
    }

    /// The roots its calls read and write under now.
    pub fn roots(&self) -> &[PathBuf] {
        &self.setup.roots
    }

    /// The workspace's roots changed (or, behind the seams, the call's
    /// workspace is another).
    pub fn set_roots(&mut self, roots: Vec<PathBuf>) {
        self.setup.roots = roots.clone();
        self.store.data_mut().roots = roots;
    }

    /// Asks the instance for its actions and test runners.
    fn list(&mut self) -> Result<(), String> {
        let actions_export = self.exports.actions.clone();
        if let Some(a) = actions_export {
            let listed = self.call(CALL_EPOCHS, Kind::Query, Context::default(), |s| {
                a.call_list(s)
            })?;
            if listed.0.len() > MAX_ACTIONS {
                return Err("the pack lists too many actions".into());
            }
            let mut out: Vec<Action> = Vec::new();
            for a in listed.0 {
                if !valid_id(&a.id)
                    || a.name.trim().is_empty()
                    || a.name.len() > 128
                    || out.iter().any(|old| old.guest_id == a.id)
                {
                    return Err(format!(
                        "the pack's action {:?} is invalid or listed twice",
                        a.id
                    ));
                }
                out.push(Action {
                    id: format!("{}:{}", self.setup.id, a.id),
                    name: a.name,
                    has_check: a.has_check,
                    guest_id: a.id,
                });
            }
            self.guest_actions = out.iter().map(|a| a.guest_id.clone()).collect();
            self.actions = out;
        }
        let tests_export = self.exports.tests.clone();
        if let Some(t) = tests_export {
            let (dialects, _, _) =
                self.call(CALL_EPOCHS, Kind::Query, Context::default(), |s| {
                    t.call_dialects(s)
                })?;
            if dialects.len() > MAX_ACTIONS || dialects.iter().any(|d| !valid_id(d)) {
                return Err("the pack's test runners are not plain names".into());
            }
            self.dialects = dialects;
        }
        let tool_export = self.exports.tool.clone();
        if let Some(t) = tool_export {
            let (listed, _, _) = self.call(CALL_EPOCHS, Kind::Query, Context::default(), |s| {
                t.call_tools(s)
            })?;
            self.tools = self.checks().tools(listed)?;
        }
        Ok(())
    }

    /// What checks a guest's answer about what it shows.
    fn checks(&self) -> shown::Checks<'_> {
        shown::Checks {
            pack: &self.setup.id,
            actions: &self.guest_actions,
            roots: &self.setup.roots,
        }
    }

    /// Starts the instance again: whatever it held is gone, its processes
    /// are killed with the old store.
    fn restart(&mut self) {
        let engine = self.store.engine().clone();
        if let Ok((store, exports)) = instantiate(&engine, &self.pre, &self.indices, &self.setup) {
            self.store = store;
            self.exports = exports;
        }
        self.restarts += 1;
        self.generation += 1;
    }

    /// Runs one call with `epochs` of budget, a [`Call`] set for the
    /// imports. A trap or an overrun starts the instance again.
    fn call<R>(
        &mut self,
        epochs: u64,
        kind: Kind,
        context: Context,
        f: impl FnOnce(&mut Store<Host>) -> wasmtime::Result<R>,
    ) -> Result<(R, Call, Vec<String>), String> {
        let host = self.store.data_mut();
        host.call = Some(Call::new(kind, context));
        host.notices.clear();
        self.store.set_epoch_deadline(epochs);
        let result = f(&mut self.store);
        let host = self.store.data_mut();
        let call = host.call.take();
        let notices = std::mem::take(&mut host.notices);
        // What an action said changed reaches the app as a process's news
        // does: through the wake, then `take_changed`.
        if !host.changed.is_empty() && result.is_ok() {
            if let Some(wake) = &self.setup.wake {
                wake();
            }
        }
        match (result, call) {
            (Ok(r), Some(call)) => Ok((r, call, notices)),
            (Ok(_), None) => Err("the call was lost".into()),
            (Err(error), _) => {
                self.restart();
                Err(failure(&error))
            }
        }
    }

    fn find(&self, id: &str) -> Result<Action, String> {
        self.actions
            .iter()
            .find(|a| a.id == id)
            .cloned()
            .ok_or_else(|| format!("{id} is not an action of this pack"))
    }

    fn wit_context(context: &Context) -> actions::Context {
        actions::Context {
            document: context
                .document
                .as_ref()
                .map(|d| d.path.to_string_lossy().into_owned()),
        }
    }

    /// Whether the action can run now. An action without a check can; a
    /// check that runs over or traps says no.
    pub fn check(&mut self, id: &str, context: &Context) -> bool {
        let Ok(action) = self.find(id) else {
            return false;
        };
        if !action.has_check {
            return true;
        }
        let Some(a) = self.exports.actions.clone() else {
            return false;
        };
        let wit = Self::wit_context(context);
        self.call(CHECK_EPOCHS, Kind::Query, context.clone(), |s| {
            a.call_check(s, &action.guest_id, &wit)
        })
        .is_ok_and(|(ok, _, _)| ok)
    }

    /// Runs an action. What it asked to change is made only when it
    /// returns `ok`: an error, a trap or the time limit drops it all.
    pub fn run(&mut self, id: &str, context: Context) -> Result<Outcome, String> {
        if !self.check(id, &context) {
            return Err(format!("{id} cannot run now"));
        }
        let action = self.find(id)?;
        let a = self
            .exports
            .actions
            .clone()
            .ok_or("the pack has no actions")?;
        let wit = Self::wit_context(&context);
        let (result, call, notices) = self.call(
            CALL_EPOCHS,
            Kind::Action(action.guest_id.clone()),
            context,
            |s| a.call_run(s, &action.guest_id, &wit),
        )?;
        let mut outcome = Outcome {
            notices,
            ..Outcome::default()
        };
        result.map_err(|e| {
            if outcome.notices.is_empty() {
                e
            } else {
                format!("{e} ({})", outcome.notices.join("; "))
            }
        })?;
        host::commit(call, &mut outcome);
        Ok(outcome)
    }

    /// Resumes each action whose processes have news, with `context`; one
    /// result per resumed process, by its action's id. The app calls it
    /// when [`Setup::wake`] ran.
    pub fn pump(&mut self, context: &Context) -> Vec<(String, Result<Outcome, String>)> {
        let mut out = Vec::new();
        let news = self.store.data_mut().processes.take_news();
        let Some(a) = self.exports.actions.clone() else {
            return out;
        };
        for (process, guest_id) in news {
            let id = format!("{}:{}", self.setup.id, guest_id);
            let wit = Self::wit_context(context);
            let result = self
                .call(
                    CALL_EPOCHS,
                    Kind::Action(guest_id.clone()),
                    context.clone(),
                    |s| a.call_resume(s, &guest_id, process, &wit),
                )
                .and_then(|(result, call, notices)| {
                    result?;
                    let mut outcome = Outcome {
                        notices,
                        ..Outcome::default()
                    };
                    host::commit(call, &mut outcome);
                    Ok(outcome)
                });
            out.push((id, result));
        }
        self.store.data_mut().processes.forget_ended();
        out
    }

    /// How many of its processes the host still holds.
    pub fn processes(&self) -> usize {
        self.store.data().processes.len()
    }

    /// The process id (and so the group's) of one of its processes.
    pub fn process_pid(&self, process: u32) -> Option<u32> {
        self.store.data().processes.pid(process)
    }

    /// Kills every process of the pack, each group whole (the workspace
    /// closed). Dropping the pack does the same.
    pub fn stop_processes(&mut self) {
        self.store.data_mut().processes.stop_all();
    }

    /// A reader for one run of the test runner `dialect`.
    pub fn reader(&mut self, dialect: &str) -> Result<Reader, String> {
        let t = self
            .exports
            .tests
            .clone()
            .ok_or("the pack has no test runner")?;
        if !self.dialects.iter().any(|d| d == dialect) {
            return Err(format!("the pack reads no test runner {dialect}"));
        }
        let (resource, _, _) = self.call(CALL_EPOCHS, Kind::Query, Context::default(), |s| {
            t.reader().call_constructor(s, dialect)
        })?;
        Ok(Reader {
            resource,
            generation: self.generation,
        })
    }

    fn live(&self, reader: &Reader) -> Result<test_runner::Guest, String> {
        if reader.generation != self.generation {
            return Err("the pack was started again; the run's reader is gone".into());
        }
        self.exports
            .tests
            .clone()
            .ok_or_else(|| "the pack has no test runner".into())
    }

    /// The events of one line of the run's output.
    pub fn feed(
        &mut self,
        reader: &Reader,
        stream: world::Stream,
        line: &str,
    ) -> Result<Vec<world::TestEvent>, String> {
        let t = self.live(reader)?;
        let resource = reader.resource;
        self.call(CALL_EPOCHS, Kind::Query, Context::default(), |s| {
            t.reader().call_feed(s, resource, stream, line)
        })
        .map(|(events, _, _)| events)
    }

    /// The run ended: what was still waiting. The reader is gone after.
    pub fn finish(&mut self, reader: Reader) -> Result<Vec<world::TestEvent>, String> {
        let t = self.live(&reader)?;
        let resource = reader.resource;
        let events = self
            .call(CALL_EPOCHS, Kind::Query, Context::default(), |s| {
                t.reader().call_finish(s, resource)
            })
            .map(|(events, _, _)| events);
        if reader.generation == self.generation {
            let _ = resource.resource_drop(&mut self.store);
        }
        events
    }

    /// The build tool's project at `manifest`, from `text` (the manifest's
    /// text or its program's output), as a tree.
    pub fn project(&mut self, manifest: &Path, text: &str) -> Result<Vec<Node>, String> {
        let b = self
            .exports
            .build
            .clone()
            .ok_or("the pack has no build tool")?;
        let manifest = manifest.to_string_lossy().into_owned();
        let (rows, _, _) = self.call(CALL_EPOCHS, Kind::Query, Context::default(), |s| {
            b.call_project(s, &manifest, text)
        })?;
        tree(rows?)
    }

    /// The run.json row (JSON) the action `action` of node `node` starts.
    pub fn launch(
        &mut self,
        manifest: &Path,
        node: &str,
        action: &str,
    ) -> Result<Option<String>, String> {
        let b = self
            .exports
            .build
            .clone()
            .ok_or("the pack has no build tool")?;
        let manifest = manifest.to_string_lossy().into_owned();
        self.call(CALL_EPOCHS, Kind::Query, Context::default(), |s| {
            b.call_launch(s, &manifest, node, action)
        })
        .map(|(row, _, _)| row)
    }

    /// The hints and findings of a manifest's text.
    pub fn survey(&mut self, manifest: &Path, text: &str) -> Result<world::Survey, String> {
        let h = self
            .exports
            .help
            .clone()
            .ok_or("the pack has no manifest help")?;
        let manifest = manifest.to_string_lossy().into_owned();
        self.call(CALL_EPOCHS, Kind::Query, Context::default(), |s| {
            h.call_survey(s, &manifest, text)
        })
        .map(|(survey, _, _)| survey)
    }

    /// The completion at the char `offset` of a manifest's text.
    pub fn complete(
        &mut self,
        manifest: &Path,
        text: &str,
        offset: usize,
    ) -> Result<world::Completion, String> {
        let h = self
            .exports
            .help
            .clone()
            .ok_or("the pack has no manifest help")?;
        let manifest = manifest.to_string_lossy().into_owned();
        let offset = u32::try_from(offset).map_err(|_| "the offset is too large")?;
        self.call(CALL_EPOCHS, Kind::Query, Context::default(), |s| {
            h.call_complete(s, &manifest, text, offset)
        })
        .map(|(completion, _, _)| completion)
    }

    /// Its tools, as listed when it loaded.
    pub fn tools(&self) -> &[shown::ToolInfo] {
        &self.tools
    }

    /// What its actions said changed since the last ask; asked once each
    /// time the wake ran.
    pub fn take_changed(&mut self) -> Vec<shown::Surface> {
        std::mem::take(&mut self.store.data_mut().changed)
            .into_iter()
            .map(Into::into)
            .collect()
    }

    /// What tool `id` shows now.
    pub fn tool_model(&mut self, id: &str, context: &Context) -> Result<shown::ToolModel, String> {
        let t = self.exports.tool.clone().ok_or("the pack has no tool")?;
        if !self.tools.iter().any(|t| t.id == id) {
            return Err(format!("the pack has no tool {id}"));
        }
        let wit = Self::wit_context(context);
        let (model, _, _) = self.call(CALL_EPOCHS, Kind::Query, context.clone(), |s| {
            t.call_model(s, id, &wit)
        })?;
        self.checks().model(model?)
    }

    /// Its status items for the context's document.
    pub fn status(&mut self, context: &Context) -> Result<Vec<shown::StatusItem>, String> {
        let st = self
            .exports
            .status
            .clone()
            .ok_or("the pack has no status items")?;
        let wit = Self::wit_context(context);
        let (items, _, _) = self.call(CALL_EPOCHS, Kind::Query, context.clone(), |s| {
            st.call_items(s, &wit)
        })?;
        Ok(self.checks().status(items))
    }

    /// Its settings page ([`shown::parse_schema`]).
    pub fn settings_page(&mut self) -> Result<Vec<shown::Setting>, String> {
        let p = self
            .exports
            .settings
            .clone()
            .ok_or("the pack has no settings page")?;
        let (text, _, _) = self.call(CALL_EPOCHS, Kind::Query, Context::default(), |s| {
            p.call_schema(s)
        })?;
        if text.len() > 256 * 1024 {
            return Err("the settings schema is larger than 256 KiB".into());
        }
        shown::parse_schema(&text)
    }

    /// The code vision entries of the context's document.
    pub fn code_vision(&mut self, context: &Context) -> Result<Vec<shown::VisionEntry>, String> {
        let v = self
            .exports
            .vision
            .clone()
            .ok_or("the pack has no code vision")?;
        let wit = Self::wit_context(context);
        let (entries, _, _) = self.call(CALL_EPOCHS, Kind::Query, context.clone(), |s| {
            v.call_entries(s, &wit)
        })?;
        Ok(self.checks().vision(entries))
    }

    /// The gutter marks of the context's document (the code vision's
    /// other half, asked whenever its entries are).
    pub fn code_marks(&mut self, context: &Context) -> Result<Vec<shown::Mark>, String> {
        let v = self
            .exports
            .vision
            .clone()
            .ok_or("the pack has no code vision")?;
        let wit = Self::wit_context(context);
        let (marks, _, _) = self.call(CALL_EPOCHS, Kind::Query, context.clone(), |s| {
            v.call_marks(s, &wit)
        })?;
        Ok(self.checks().marks(marks))
    }

    /// Its Goto group, once per opening of Goto.
    pub fn goto_group(&mut self, context: &Context) -> Result<shown::GotoGroup, String> {
        let g = self
            .exports
            .goto
            .clone()
            .ok_or("the pack has no Goto group")?;
        let wit = Self::wit_context(context);
        let (group, _, _) = self.call(CALL_EPOCHS, Kind::Query, context.clone(), |s| {
            g.call_group(s, &wit)
        })?;
        Ok(self.checks().goto(group))
    }
}

/// The rows of a project, each after its parent, as a tree.
fn tree(rows: Vec<world::FlatNode>) -> Result<Vec<Node>, String> {
    if rows.len() > MAX_NODES {
        return Err("the project has too many rows".into());
    }
    let mut parents = Vec::with_capacity(rows.len());
    let mut nodes = Vec::with_capacity(rows.len());
    for (ix, row) in rows.into_iter().enumerate() {
        if row.parent.is_some_and(|p| p as usize >= ix) {
            return Err(format!("the project's row {ix} comes before its parent"));
        }
        parents.push(row.parent.map(|p| p as usize));
        nodes.push(Some(Node {
            id: row.id,
            label: row.label,
            note: row.note,
            icon: row.icon,
            tip: row.tip,
            file: row.file.map(PathBuf::from),
            actions: row.actions,
            check: row.check,
            children: Vec::new(),
        }));
    }
    // From the last row up, each joins its parent: a child's own children
    // are all in it by then.
    let mut top = Vec::new();
    for ix in (0..nodes.len()).rev() {
        let node = nodes[ix].take().expect("each row is taken once");
        match parents[ix] {
            Some(p) => nodes[p]
                .as_mut()
                .expect("a parent comes before")
                .children
                .insert(0, node),
            None => top.insert(0, node),
        }
    }
    Ok(top)
}

/// Feeds what wasmtime hashes into SHA-256.
struct Sha(sha2::Sha256);

impl std::hash::Hasher for Sha {
    fn write(&mut self, bytes: &[u8]) {
        sha2::Digest::update(&mut self.0, bytes);
    }
    fn finish(&self) -> u64 {
        0
    }
}

/// The name a component's compiled form is kept under: its bytes and
/// everything compiled code depends on (wasmtime's version, its settings,
/// the machine), so a new pack or a new wasmtime is a new name.
fn cache_key(engine: &Engine, bytes: &[u8]) -> String {
    use sha2::Digest;
    use std::hash::Hash;
    let mut sha = Sha(sha2::Sha256::new());
    engine.precompile_compatibility_hash().hash(&mut sha);
    sha.0.update((bytes.len() as u64).to_le_bytes());
    sha.0.update(bytes);
    sha.0
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A compiled form as the cache keeps it: the SHA-256 of the code, then
/// what `Component::serialize` wrote.
fn from_cache(engine: &Engine, stored: &[u8]) -> Option<Component> {
    use sha2::Digest;
    let (digest, code) = stored.split_at_checked(32)?;
    if sha2::Sha256::digest(code).as_slice() != digest {
        return None;
    }
    // SAFETY: `deserialize` runs the bytes as native code unchecked. These
    // are what `Component::serialize` wrote for an engine with this one's
    // compatibility hash (in the file's name), read back whole (the digest
    // matches), from a cache folder of WEEP's own that only the user's own
    // programs write.
    unsafe { Component::deserialize(engine, code) }.ok()
}

/// The component compiled, from `cache` when it holds it (`true`), kept
/// there when it did not. Without a cache, or one that cannot be read or
/// written, it is simply compiled.
fn compile(
    engine: &Engine,
    bytes: &[u8],
    cache: Option<&Path>,
) -> Result<(Component, bool), String> {
    let Some(dir) = cache else {
        return Ok((
            Component::new(engine, bytes).map_err(|e| e.to_string())?,
            false,
        ));
    };
    let file = dir.join(format!("{}.cwasm", cache_key(engine, bytes)));
    if let Some(component) = std::fs::read(&file)
        .ok()
        .and_then(|stored| from_cache(engine, &stored))
    {
        return Ok((component, true));
    }
    let component = Component::new(engine, bytes).map_err(|e| e.to_string())?;
    if let Ok(code) = component.serialize() {
        let _ = keep(dir, &file, &code);
    }
    Ok((component, false))
}

/// Writes compiled code into the cache beside its digest, through a
/// temporary file so a reader never sees half of one, and drops the oldest
/// entries past [`MAX_CACHED`].
fn keep(dir: &Path, file: &Path, code: &[u8]) -> std::io::Result<()> {
    use sha2::Digest;
    std::fs::create_dir_all(dir)?;
    let mut stored = sha2::Sha256::digest(code).to_vec();
    stored.extend_from_slice(code);
    let temporary = file.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&temporary, &stored)?;
    std::fs::rename(&temporary, file)?;
    let mut entries: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "cwasm"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if entries.len() > MAX_CACHED {
        entries.sort();
        for (_, old) in &entries[..entries.len() - MAX_CACHED] {
            let _ = std::fs::remove_file(old);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(parent: Option<u32>, id: &str) -> world::FlatNode {
        world::FlatNode {
            parent,
            id: id.into(),
            label: id.into(),
            note: String::new(),
            icon: None,
            tip: None,
            file: None,
            actions: Vec::new(),
            check: None,
        }
    }

    #[test]
    fn rows_become_a_tree() {
        let t = tree(vec![
            flat(None, "a"),
            flat(Some(0), "a/1"),
            flat(Some(1), "a/1/x"),
            flat(Some(0), "a/2"),
            flat(None, "b"),
        ])
        .unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].children.len(), 2);
        assert_eq!(t[0].children[0].children[0].id, "a/1/x");
        assert_eq!(t[0].children[1].id, "a/2");
        assert_eq!(t[1].id, "b");
        assert!(tree(vec![flat(Some(0), "self")]).is_err());
        assert!(tree(vec![flat(None, "a"), flat(Some(5), "b")]).is_err());
    }

    #[test]
    fn ids_are_plain() {
        for id in ["", "a:b", "a/b", "..", "a_b", "a b"] {
            assert!(!valid_id(id), "{id}");
        }
        assert!(valid_id("rust-tools"));
    }

    #[test]
    fn the_cache_key_follows_the_component() {
        let host = PackHost::new(None).unwrap();
        let a = cache_key(&host.engine, b"one");
        assert_eq!(a.len(), 64);
        assert_eq!(a, cache_key(&host.engine, b"one"));
        assert_ne!(a, cache_key(&host.engine, b"two"));
        assert!(from_cache(&host.engine, b"short").is_none());
        assert!(from_cache(&host.engine, &[0; 40]).is_none());
    }
}
