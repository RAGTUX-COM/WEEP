//! The Docker tool's side of the workspace (`docker_tool.rs`,
//! `docs/docker.md`): the daemon looked at while the tool is in view and
//! at no other time, what is done to a row, its logs in a run tab, its
//! shell in a terminal, what Docker knows of it as a read-only document.
//!
//! The look ([`Workspace::docker_watch`]): one loop while the tool shows.
//! It reads the four lists, then keeps one `docker events` process whose
//! lines wake it, and reads again. A daemon that is down is asked every few
//! seconds; a program that is missing or a daemon that refuses the user
//! only by Refresh or when the tool is shown again. The tool out of view,
//! the loop ends within a second, and the process with it.

use super::*;
use crate::actions::{DockerJumpToTool, DockerNewTool};
use crate::dialog::DialogButton;
use crate::docker_tool::{DockerTool, DockerToolEvent};
use crate::run_tool::RunStep;
use futures::channel::{mpsc, oneshot};
use futures::StreamExt;
use std::time::{Duration, Instant};
use weep_docker::act::{self, Act};
use weep_docker::tree::{short, Key};
use weep_docker::watch::{Signal, Watch};
use weep_docker::{Docker, Error, Snapshot};
use weep_terminal::profile::{find_program, Profile};

/// How often the loop asks whether the tool is still in view.
const IN_VIEW: Duration = Duration::from_secs(1);
/// Events come in bursts (a container's start is several): one look for one.
const BURST: Duration = Duration::from_millis(250);
/// How long after `docker events` was started the lists are read once more:
/// what changed before it was connected is in no event.
const CONNECTED: Duration = Duration::from_secs(2);
/// How often a daemon that does not answer is asked again, and how soon an
/// events process that ended is started again.
const AGAIN: Duration = Duration::from_secs(5);

/// What wakes the loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wake {
    Refresh,
    Event(Signal),
}

pub(super) struct DockerState {
    pub tool: Entity<DockerTool>,
    /// The running loop's wake, while the tool is in view.
    wake: Option<mpsc::UnboundedSender<Wake>>,
}

impl DockerState {
    pub fn new(cx: &mut Context<Workspace>) -> DockerState {
        let tool = cx.new(DockerTool::new);
        cx.subscribe(&tool, Workspace::on_docker_event).detach();
        DockerState { tool, wake: None }
    }
}

pub(super) fn actions(d: Div, cx: &Context<Workspace>) -> Div {
    d.on_action(cx.listener(|this, _: &DockerJumpToTool, window, cx| {
        this.jump_to_tool(Tool::Docker, window, cx)
    }))
    // The tool is one a window, as the Git tool: a new one is it.
    .on_action(cx.listener(|this, _: &DockerNewTool, window, cx| {
        this.jump_to_tool(Tool::Docker, window, cx)
    }))
}

/// Where a started `docker run` writes its container's id, in WEEP's cache.
pub(crate) fn run_folder() -> Option<PathBuf> {
    super::manifest::cache_dir("docker", |k| std::env::var_os(k))
}

/// When to look next after a look that gave `found` at `now`: `watched`
/// when an events process was started just then.
fn next_look(found: Result<(), &Error>, watched: bool, now: Instant) -> Option<Instant> {
    match found {
        Ok(()) => watched.then_some(now + CONNECTED),
        Err(Error::Down(_) | Error::TimedOut(_)) => Some(now + AGAIN),
        // Asking again gives the same: the user's turn.
        Err(_) => None,
    }
}

/// When to look next after `wake`, a look being `due` already or not.
fn after_wake(wake: Wake, due: Option<Instant>, now: Instant) -> Option<Instant> {
    let at = match wake {
        Wake::Refresh => now,
        Wake::Event(_) => now + BURST,
    };
    Some(due.map_or(at, |due| due.min(at)))
}

/// `work` on a thread of its own: a call to Docker may take minutes, and
/// the background executor's threads are few.
fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> oneshot::Receiver<T> {
    let (tx, rx) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    rx
}

/// What a row is called in a tab's name, a notification and a file's name.
fn name_of(key: &Key, snapshot: Option<&Snapshot>) -> String {
    match key {
        Key::Group(group) => group.title().to_string(),
        Key::Project(name) | Key::Volume(name) => name.clone(),
        Key::Container(id) => snapshot
            .and_then(|s| s.container(id))
            .map_or_else(|| short(id).to_string(), |c| c.name.clone()),
        Key::Image { id, name } => name.clone().unwrap_or_else(|| short(id).to_string()),
        Key::Network(id) => snapshot
            .and_then(|s| s.networks.iter().find(|n| n.id == *id))
            .map_or_else(|| short(id).to_string(), |n| n.name.clone()),
    }
}

impl Workspace {
    fn docker(cx: &App) -> Docker {
        Docker::new(Self::settings(cx).docker_executable_path())
    }

    /// Whether the Docker tool is the shown tab of an open panel, or of a
    /// split.
    fn docker_in_view(&self) -> bool {
        let shown = |t: Option<&ToolTab>| t.is_some_and(|t| t.tool == Tool::Docker);
        !self.window_closed
            && (self
                .panels
                .iter()
                .any(|p| p.open && p.halves.iter().any(|h| shown(h.tools.get(h.active))))
                || self.panes.iter().any(|p| match p.active_tab() {
                    Some(Tab {
                        view: TabView::Tool(hosted),
                        ..
                    }) => shown(Some(&hosted.tab)),
                    _ => false,
                }))
    }

    fn on_docker_event(
        &mut self,
        tool: Entity<DockerTool>,
        event: &DockerToolEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            DockerToolEvent::Shown => self.docker_watch(cx),
            DockerToolEvent::Refresh => self.docker_refresh(cx),
            DockerToolEvent::Act(key, act) => self.docker_act(key.clone(), *act, cx),
            DockerToolEvent::Logs(key) => self.docker_logs(key, cx),
            DockerToolEvent::Inspect(key) => self.docker_inspect(key.clone(), cx),
            // These two need the window.
            DockerToolEvent::Shell(_) | DockerToolEvent::Menu { .. } => {
                let (event, window) = (event.clone(), self.window);
                let this = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| match &event {
                            DockerToolEvent::Shell(key) => this.docker_shell(key, window, cx),
                            DockerToolEvent::Menu { at, entries } => {
                                let entries = std::mem::take(&mut *entries.borrow_mut());
                                let focus = window.focused(cx).or(Some(tool.focus_handle(cx)));
                                this.open_menu(entries, *at, focus, cx);
                            }
                            _ => {}
                        });
                    });
                });
            }
        }
    }

    fn docker_refresh(&mut self, cx: &mut Context<Self>) {
        match &self.docker.wake {
            Some(wake) => {
                let _ = wake.unbounded_send(Wake::Refresh);
            }
            None => self.docker_watch(cx),
        }
    }

    /// The loop of the module's comment. One at a time.
    fn docker_watch(&mut self, cx: &mut Context<Self>) {
        if self.docker.wake.is_some() {
            return;
        }
        let (tx, mut rx) = mpsc::unbounded::<Wake>();
        self.docker.wake = Some(tx.clone());
        cx.spawn(async move |this, cx| {
            let mut watch: Option<(Docker, Watch)> = None;
            let mut started: Option<Instant> = None;
            let mut due = Some(Instant::now());
            loop {
                let state = this.update(cx, |this, cx| {
                    this.docker_in_view().then(|| Self::docker(cx))
                });
                let Ok(Some(docker)) = state else { break };
                // The setting names another program now.
                if watch.as_ref().is_some_and(|(of, _)| *of != docker) {
                    watch = None;
                    started = None;
                    due = Some(Instant::now());
                }
                if due.is_some_and(|at| at <= Instant::now()) {
                    let asked = docker.clone();
                    let Ok(found) = off_thread(move || Snapshot::read(&asked)).await else {
                        break;
                    };
                    let now = Instant::now();
                    let rested = started.is_none_or(|at| now >= at + AGAIN);
                    let mut begun = false;
                    if found.is_err() {
                        watch = None;
                    } else if watch.is_none() && rested {
                        let tx = tx.clone();
                        let on = move |signal| {
                            let _ = tx.unbounded_send(Wake::Event(signal));
                        };
                        started = Some(now);
                        watch = Watch::start(&docker, on).ok().map(|w| (docker, w));
                        begun = watch.is_some();
                    }
                    due = next_look(found.as_ref().map(|_| ()), begun, now);
                    if watch.is_none() && found.is_ok() {
                        due = Some(now + AGAIN);
                    }
                    let shown = this.update(cx, |this, cx| {
                        this.docker.tool.update(cx, |t, cx| t.set_found(found, cx))
                    });
                    if shown.is_err() {
                        break;
                    }
                }
                let now = Instant::now();
                let wait = due.map_or(IN_VIEW, |at| at.saturating_duration_since(now).min(IN_VIEW));
                let timer = cx.background_executor().timer(wait);
                futures::pin_mut!(timer);
                if let futures::future::Either::Left((Some(wake), _)) =
                    futures::future::select(rx.next(), timer).await
                {
                    if wake == Wake::Event(Signal::Ended) {
                        watch = None;
                    }
                    due = after_wake(wake, due, Instant::now());
                }
            }
            // Killed and waited for off the main thread.
            if let Some(watch) = watch {
                let _ = off_thread(move || drop(watch)).await;
            }
            let _ = this.update(cx, |this, cx| {
                this.docker.wake = None;
                this.docker.tool.update(cx, |t, _| t.set_watched(false));
                // Shown again meanwhile: a frame asks for a new loop.
                if this.docker_in_view() {
                    this.docker.tool.update(cx, |_, cx| cx.notify());
                }
            });
        })
        .detach();
    }

    /// Start, Stop, Restart at once; a deletion after Fleet's confirm
    /// dialog. What is run is decided before the question: what came since
    /// is not deleted with it.
    fn docker_act(&mut self, key: Key, act: Act, cx: &mut Context<Self>) {
        let tool = self.docker.tool.read(cx);
        let Some(snapshot) = tool.snapshot() else {
            return;
        };
        if tool.is_going(&key) || !act::offered(&key, snapshot).contains(&act) {
            return;
        }
        let calls = act::calls(&key, act, snapshot);
        let name = name_of(&key, Some(snapshot));
        if act != Act::Delete {
            self.docker_run(key, act, name, calls, cx);
            return;
        }
        let Some((title, message)) = act::delete_question(&key, snapshot) else {
            return;
        };
        let buttons = vec![
            DialogButton::dangerous("Delete"),
            DialogButton::secondary("Cancel"),
        ];
        // The keys go back to the tree, not to the editor.
        let tree = tool.focus_handle(cx);
        let keys = tree.clone();
        let on = move |this: &mut Self, choice, cx: &mut Context<Self>| {
            if choice != 0 {
                return;
            }
            this.docker_run(key, act, name, calls, cx);
            // Once the dialog has given them to the editor.
            let window = this.window;
            cx.defer(move |cx| {
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| keys.focus(window, cx));
                })
            });
        };
        self.confirm(title, Some(message.into()), buttons, cx, on);
        self.dialog_terminal = Some(tree);
    }

    fn docker_run(
        &mut self,
        key: Key,
        act: Act,
        name: String,
        calls: Vec<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        let tool = self.docker.tool.clone();
        tool.update(cx, |t, cx| t.set_going(key.clone(), Some(act), cx));
        let docker = Self::docker(cx);
        // The lists are read again before the row stops saying "stopping…".
        let done = off_thread(move || (act::run(&docker, &calls), Snapshot::read(&docker)));
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                tool.update(cx, |t, cx| {
                    t.set_going(key, None, cx);
                    if let Ok((_, Ok(now))) = &done {
                        t.set_found(Ok(now.clone()), cx);
                    }
                });
                if let Ok((Err(error), _)) = done {
                    let title = format!("Cannot {} {name}", act.label().to_lowercase());
                    this.notify_error(&title, error.text(), cx);
                }
            });
        })
        .detach();
    }

    /// A container's or a project's logs, followed in a run tab: its Stop
    /// ends the following, not the container.
    fn docker_logs(&mut self, key: &Key, cx: &mut Context<Self>) {
        let Some(args) = act::logs(key) else {
            return;
        };
        let name = name_of(key, self.docker.tool.read(cx).snapshot());
        let kind = match key {
            Key::Project(_) => weep_run::docker::COMPOSE_UP,
            _ => weep_run::docker::RUN,
        };
        let command = weep_run::Command {
            program: Self::docker(cx).program.to_string_lossy().into_owned(),
            display: format!("docker {}", args.join(" ")),
            args,
            cwd: act::neutral_folder(),
            env: Vec::new(),
        };
        let step = RunStep {
            name: format!("{name} logs"),
            kind: kind.to_string(),
            command,
        };
        self.start_run_steps(vec![step], cx);
    }

    /// A shell in a running container, in a terminal tab. The program by
    /// its place on WEEP's own `PATH`: a terminal's begins with the
    /// workspace's `node_modules/.bin`, which must not name it.
    fn docker_shell(&mut self, key: &Key, window: &mut Window, cx: &mut Context<Self>) {
        let Key::Container(id) = key else {
            return;
        };
        let name = name_of(key, self.docker.tool.read(cx).snapshot());
        let program = Self::docker(cx).program;
        let program = if program.components().count() == 1 {
            let path: Vec<PathBuf> = std::env::var_os("PATH")
                .map(|p| std::env::split_paths(&p).collect())
                .unwrap_or_default();
            match find_program(&program.to_string_lossy(), &path, cfg!(windows)) {
                Some(found) => found,
                None => {
                    let missing = Error::Missing(program.display().to_string());
                    self.notify_error("Cannot open a shell", missing.text(), cx);
                    return;
                }
            }
        } else {
            program
        };
        let profile = Profile::new(name, program.to_string_lossy(), act::shell(id));
        // Not brought back after a restart, where it would be the machine's
        // own shell under the container's name.
        self.debuggee_terminals.push(self.next_terminal);
        self.new_terminal(Some(profile), true, window, cx);
    }

    /// What Docker knows of the row's object, a read-only document whose
    /// file is the owner's alone (an environment often holds secrets) and
    /// goes with its tab.
    fn docker_inspect(&mut self, key: Key, cx: &mut Context<Self>) {
        if !act::inspects(&key) {
            return;
        }
        let name = name_of(&key, self.docker.tool.read(cx).snapshot());
        let docker = Self::docker(cx);
        let asked = off_thread(move || act::inspect(&docker, &key));
        cx.spawn(async move |this, cx| {
            let Ok(answer) = asked.await else { return };
            let _ = this.update(cx, |this, cx| {
                let failed = format!("Cannot inspect {name}");
                match answer {
                    Ok(text) => {
                        let file = super::http::inspection_file_name(&name);
                        if this.open_kept_text(&failed, &file, &text, cx).is_some() {
                            this.focus_active_editor(cx);
                        }
                    }
                    Err(error) => this.notify_error(&failed, error.text(), cx),
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_daemon_that_is_down_is_asked_again_and_one_that_refuses_is_not() {
        let now = Instant::now();
        assert_eq!(next_look(Ok(()), true, now), Some(now + CONNECTED));
        assert_eq!(next_look(Ok(()), false, now), None);
        let down = Error::Down("x".into());
        assert_eq!(next_look(Err(&down), false, now), Some(now + AGAIN));
        let missing = Error::Missing("docker".into());
        assert_eq!(next_look(Err(&missing), false, now), None);
    }

    #[test]
    fn a_burst_of_events_is_one_look() {
        let now = Instant::now();
        let changed = Wake::Event(Signal::Changed);
        let first = after_wake(changed, None, now);
        assert_eq!(first, Some(now + BURST));
        let later = now + BURST / 2;
        assert_eq!(after_wake(changed, first, later), first);
        assert_eq!(after_wake(Wake::Refresh, first, later), Some(later));
    }

    #[test]
    fn a_row_no_list_names_goes_by_its_id() {
        let id = "0123456789abcdef".to_string();
        assert_eq!(name_of(&Key::Container(id.clone()), None), short(&id));
        assert_eq!(name_of(&Key::Volume("data".into()), None), "data");
        let image = Key::Image {
            id: id.clone(),
            name: None,
        };
        assert_eq!(name_of(&image, None), short(&id));
    }
}
