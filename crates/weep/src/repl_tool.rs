//! A language's console (REPL) as a tool: the Python pack's, behind Fleet's
//! `python/console/new-tool` and `python/console/jump-to-tool`
//! (`docs/python.md`, "The console"), and F# Interactive, WEEP's own
//! `weep/fsharp/interactive/*` (`docs/csharp.md`, rung 6). The language
//! fills a [`ReplLanguage`]; nothing here names one.
//!
//! WEEP's own console on `weep-repl`, not the interpreter's REPL in a
//! terminal: an input field with the typed history (Up, Down), an entry
//! over several lines (Enter opens another line while the entry needs one,
//! `needs_more`; Shift+Enter always does), the input highlighted as the
//! language. Its form is the Debugger Console's, which was measured in
//! Fleet (batch 13): each entry a block, its input after a chevron on a
//! band of `background.secondary`, what it wrote under it (the error
//! stream in `text.dangerous`), the time it took and "rerun" at the right;
//! the field on a band across the bottom. The lines being typed for an
//! entry stand above the field on that band. What Fleet's own Python
//! console looks like was not seen (it needs Fleet's IntelliJ backend), so
//! every choice past the Debugger Console's form is an estimate, listed in
//! `docs/fleet-probe.md`.
//!
//! Ctrl+C with nothing selected in the field interrupts the running entry
//! (else drops the lines being typed); "Restart" at the band's right (and
//! `weep/python/console/restart`) ends the process and starts a new one; an
//! exit is said in the run tool's words. A process starts when the tool is
//! made (on the user's action) and never before. Key context: `ReplConsole`.

use crate::actions::{
    FsharpInteractiveInterrupt, FsharpInteractiveRestart, PopupDown, PopupUp,
    PythonConsoleInterrupt, PythonConsoleRestart,
};
use crate::assets::icon;
use crate::debugger::elapsed_text;
use crate::editor::styled_line;
use crate::git_tool::tui_list;
use crate::input::{InputCopy, InputEvent, TextInput};
use crate::settings::AppSettings;
use crate::skin::{self, Cell, FrameBars, RowScroll, Skin};
use crate::theme::{Metrics, Theme};
use futures::channel::mpsc::{unbounded, UnboundedReceiver};
use futures::StreamExt;
use gpui::{
    div, prelude::*, px, AnyElement, App, Context, ElementId, Entity, EventEmitter, FocusHandle,
    Focusable, Hsla, KeyBinding, Render, ScrollHandle, SharedString, StyledText, Task, TextRun,
    Window,
};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;
use weep_repl::transcript::{Item, Row};
use weep_repl::{Event, History, Session, Spec, Status, Transcript};
use weep_syntax::{Highlighter, Language};

/// What a language gives its console.
pub struct ReplLanguage {
    /// The language table's row whose file in the workspace brings it.
    pub id: &'static str,
    /// The tool's name ("Python REPL", Fleet's actions' word).
    pub title: &'static str,
    /// The field's hint while the console waits (estimate).
    pub hint: &'static str,
    pub highlight: Language,
    /// Whether an entry needs another line before it runs.
    pub needs_more: fn(&str) -> bool,
    /// The indent of the line Enter opens.
    pub next_indent: fn(&str) -> String,
    /// The process in the workspace's root with these variables.
    pub spec: fn(&Path, Vec<(String, String)>) -> Spec,
    /// The lines sent from a file when nothing is selected, from the
    /// caret's line.
    pub statement_at: fn(&str, usize) -> Option<std::ops::Range<usize>>,
    /// Code sent from line `n` (0-based) of a file, as the process gets it
    /// (F#'s line directive; Python's as it is).
    pub locate: fn(&str, &Path, usize) -> String,
    /// The editor menu's row that sends code here, and its action.
    pub send_label: &'static str,
    pub send_id: &'static str,
}

fn as_it_is(code: &str, _: &Path, _: usize) -> String {
    code.to_string()
}

/// The Python pack's console.
pub static PYTHON: ReplLanguage = ReplLanguage {
    id: "python",
    title: "Python REPL",
    hint: "Python code",
    highlight: Language::Python,
    needs_more: weep_repl::python::needs_more,
    next_indent: weep_repl::python::next_indent,
    spec: weep_repl::python::spec,
    statement_at: weep_repl::python::statement_at,
    locate: as_it_is,
    send_label: "Send to Python REPL",
    send_id: "weep/python/console/send",
};

/// The C# and F# pack's F# Interactive (`dotnet fsi`; Rider's tool's name,
/// its "Send Line" and "Send Selection" as one row, `docs/csharp.md`).
pub static FSHARP: ReplLanguage = ReplLanguage {
    id: "fsharp",
    title: "F# Interactive",
    hint: "F# code",
    highlight: Language::FSharp,
    needs_more: weep_repl::fsharp::needs_more,
    next_indent: weep_repl::fsharp::next_indent,
    spec: weep_repl::fsharp::spec,
    statement_at: weep_repl::fsharp::statement_at,
    locate: weep_repl::fsharp::located,
    send_label: "Send to F# Interactive",
    send_id: "weep/fsharp/interactive/send",
};

/// Estimates: the field's hints and the band's links.
const HINT_BUSY: &str = "Running… Ctrl+C interrupts";
const HINT_ASKED: &str = "Input for the program";
const HINT_ENDED: &str = "Enter starts a new process";
const RERUN: &str = "rerun";
const RESTART: &str = "Restart";
const RESTARTED: &str = "Restarted";

pub fn bind_keys(cx: &mut App) {
    // On macOS Ctrl+C is not the field's copy; here it is, and the console
    // takes it before the field when nothing is selected.
    // Up and Down walk the history, as in the Debugger Console.
    let console = Some("ReplConsole");
    cx.bind_keys([
        KeyBinding::new("ctrl-c", PythonConsoleInterrupt, console),
        KeyBinding::new("up", PopupUp, console),
        KeyBinding::new("down", PopupDown, console),
    ]);
}

pub struct ReplView {
    language: &'static ReplLanguage,
    root: PathBuf,
    env: Vec<(String, String)>,
    session: Option<Session>,
    _pump: Option<Task<()>>,
    transcript: Transcript,
    history: History,
    /// The lines typed so far of an entry that needs more.
    pending: Vec<String>,
    /// The code waits for a line (`input()`).
    asked: bool,
    /// When the running entry started.
    started: Option<Instant>,
    /// Entries sent while one runs, run in turn: as shown, as sent.
    queue: VecDeque<(String, String)>,
    /// The interpreter started, said under its version line once it is up
    /// (`None` once said: the console is ready).
    program_line: Option<String>,
    input: Entity<TextInput>,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    drawn: usize,
    stick: bool,
    highlighter: Highlighter,
    code: HashMap<String, (SharedString, Vec<TextRun>)>,
    code_theme: String,
    tui_grid: Rc<std::cell::Cell<(usize, usize)>>,
    tui_bars: FrameBars,
    tui_scroll: RowScroll,
    /// A start held back because a toolchain applied here went from the
    /// disk: the workspace finds its toolchains again first
    /// ([`ReplEvent::ToolchainGone`]), then [`ReplView::start_now`].
    held: bool,
}

/// What the console asks of the workspace.
pub enum ReplEvent {
    /// A start waits: a toolchain applied in the console's folder is gone
    /// (`weep_toolchain::still_there`), so the workspace looks for the
    /// toolchains again, as before a run, and then starts it.
    ToolchainGone,
}

impl EventEmitter<ReplEvent> for ReplView {}

/// The tool's focus is its field's.
impl Focusable for ReplView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

/// A row of the console on the tui skin's grid, and the rows of the Fleet
/// skin's list before they are laid out.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    /// The version line, a note of the console's own.
    Said(String),
    Rule,
    /// A line of an entry's input; `first` gets the chevron.
    Input {
        text: String,
        first: bool,
    },
    Output(Row),
    /// The time and `rerun`, for the block at this index of the items.
    Meta(usize, String),
}

fn lines(items: &[Item]) -> Vec<Line> {
    let mut out = Vec::new();
    for (ix, item) in items.iter().enumerate() {
        match item {
            Item::Banner(text) | Item::Note(text) => {
                out.extend(text.split('\n').map(|l| Line::Said(l.to_string())))
            }
            Item::Block(b) => {
                if !out.is_empty() {
                    out.push(Line::Rule);
                }
                if !b.input.is_empty() {
                    for (i, l) in b.input.split('\n').enumerate() {
                        out.push(Line::Input {
                            text: l.to_string(),
                            first: i == 0,
                        });
                    }
                }
                out.extend(b.rows.iter().cloned().map(Line::Output));
                if let (Some(elapsed), false) = (b.elapsed, b.input.is_empty()) {
                    out.push(Line::Meta(ix, elapsed_text(elapsed)));
                }
            }
        }
    }
    out
}

fn row_color(row: &Row, theme: &Theme) -> Hsla {
    if row.error {
        theme.text_dangerous
    } else {
        theme.text_primary
    }
}

impl ReplView {
    pub fn new(
        language: &'static ReplLanguage,
        root: PathBuf,
        env: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            let mut i = TextInput::new(language.hint, cx);
            i.mono = true;
            // The tui skin: the console draws the field's `›` itself, in
            // the two cells its entries' lines keep before their code.
            i.tui_prompt = false;
            i
        });
        cx.subscribe_in(&input, window, Self::on_input).detach();
        let mut view = ReplView {
            language,
            root,
            env,
            session: None,
            _pump: None,
            transcript: Transcript::default(),
            history: History::default(),
            pending: Vec::new(),
            asked: false,
            started: None,
            queue: VecDeque::new(),
            program_line: None,
            input,
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            drawn: 0,
            stick: true,
            highlighter: Highlighter::new(),
            code: HashMap::new(),
            code_theme: String::new(),
            tui_grid: Default::default(),
            tui_bars: Default::default(),
            tui_scroll: RowScroll::default(),
            held: false,
        };
        view.start(cx);
        view
    }

    pub fn title(&self) -> &'static str {
        self.language.title
    }

    pub fn language(&self) -> &'static ReplLanguage {
        self.language
    }

    pub fn tui_bars(&self) -> FrameBars {
        self.tui_bars.clone()
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let gone = weep_toolchain::active(&self.root)
            .iter()
            .any(|t| !weep_toolchain::still_there(t));
        if gone {
            if !self.held {
                self.held = true;
                cx.emit(ReplEvent::ToolchainGone);
            }
            return;
        }
        self.start_now(cx);
    }

    /// Starts the interpreter as the toolchain resolves it now (after the
    /// workspace looked again, whatever it found).
    pub fn start_now(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.held) && self.session.is_some() {
            return;
        }
        let (tx, rx) = unbounded::<()>();
        let spec = (self.language.spec)(&self.root, self.env.clone());
        match Session::start(&spec, move || {
            let _ = tx.unbounded_send(());
        }) {
            Ok(session) => {
                let program = session.program().display().to_string();
                self.session = Some(session);
                self._pump = Some(Self::pump(rx, cx));
                self.program_line = Some(program);
            }
            Err(e) => {
                self.session = None;
                self._pump = None;
                self.transcript.note(&format!("Could not start: {e}"));
            }
        }
        self.update_hint(cx);
        cx.notify();
    }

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
        let Some(session) = &mut self.session else {
            return false;
        };
        let events = session.poll();
        let mut go_on = true;
        for event in events {
            match event {
                Event::Ready(version) => {
                    let mut text = version;
                    if let Some(program) = self.program_line.take() {
                        text = format!("{text}\n{program}");
                    }
                    self.transcript.banner(&text);
                    self.run_queued(cx);
                }
                Event::Output { text, error } => self.transcript.output(&text, error),
                Event::Input(prompt) => {
                    self.transcript.asked(&prompt);
                    self.asked = true;
                }
                Event::Done(status) => {
                    let elapsed = self.started.take().map(|s| s.elapsed()).unwrap_or_default();
                    self.transcript.done(status, elapsed);
                    self.asked = false;
                    self.run_queued(cx);
                }
                Event::Exited(code) => {
                    self.transcript.exited(code);
                    self.session = None;
                    self.asked = false;
                    self.started = None;
                    self.queue.clear();
                    go_on = false;
                }
            }
        }
        self.update_hint(cx);
        cx.notify();
        go_on
    }

    fn update_hint(&mut self, cx: &mut Context<Self>) {
        let hint = if self.session.is_none() {
            HINT_ENDED
        } else if self.asked {
            HINT_ASKED
        } else if self.transcript.running() {
            HINT_BUSY
        } else {
            self.language.hint
        };
        self.input.update(cx, |i, cx| i.set_placeholder(hint, cx));
    }

    fn on_input(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Submit { shift } => {
                let line = input.read(cx).text().to_string();
                self.submit(line, *shift, cx);
            }
            InputEvent::Tab { shift: false } => {
                // Four spaces at the caret's end of the line (estimate).
                let text = format!("{}    ", input.read(cx).text());
                input.update(cx, |i, cx| i.set_text_at_end(&text, cx));
            }
            _ => {}
        }
    }

    /// Enter in the field.
    fn submit(&mut self, line: String, more: bool, cx: &mut Context<Self>) {
        self.stick = true;
        if self.asked {
            if let Some(session) = &self.session {
                self.transcript.answered(&line);
                let _ = session.answer(&line);
            }
            self.asked = false;
            self.input.update(cx, |i, cx| i.set_text_at_end("", cx));
            self.update_hint(cx);
            cx.notify();
            return;
        }
        let mut entry = self.pending.join("\n");
        if !self.pending.is_empty() {
            entry.push('\n');
        }
        entry.push_str(&line);
        if more || (self.language.needs_more)(&entry) {
            self.pending.push(line);
            self.follow_end();
            let indent = (self.language.next_indent)(&entry);
            self.input
                .update(cx, |i, cx| i.set_text_at_end(&indent, cx));
            cx.notify();
            return;
        }
        if !self.pending.is_empty() {
            self.follow_end();
        }
        self.pending.clear();
        self.input.update(cx, |i, cx| i.set_text_at_end("", cx));
        if entry.trim().is_empty() {
            cx.notify();
            return;
        }
        self.history.push(&entry);
        self.run(entry.clone(), entry, cx);
    }

    /// Code from the editor (`weep/python/console/send`,
    /// `weep/fsharp/interactive/send`): run as typed, after what runs now;
    /// `from` the file and line it was sent from.
    pub fn send(&mut self, code: String, from: Option<(&Path, usize)>, cx: &mut Context<Self>) {
        if code.trim().is_empty() {
            return;
        }
        self.stick = true;
        self.history.push(&code);
        let wire = match from {
            Some((file, line)) => (self.language.locate)(&code, file, line),
            None => code.clone(),
        };
        self.run(code, wire, cx);
    }

    fn run(&mut self, entry: String, wire: String, cx: &mut Context<Self>) {
        if self.session.is_none() {
            // Ended: a new process, the entry run once it is up.
            self.queue.push_back((entry, wire));
            self.start(cx);
            return;
        }
        self.queue.push_back((entry, wire));
        self.run_queued(cx);
    }

    /// The next entry of the queue, when the console is up and idle.
    fn run_queued(&mut self, cx: &mut Context<Self>) {
        let ready = self
            .transcript
            .items
            .iter()
            .any(|i| matches!(i, Item::Banner(_)))
            && self.program_line.is_none();
        if !ready || self.transcript.running() {
            return;
        }
        let Some((entry, wire)) = self.queue.pop_front() else {
            return;
        };
        let Some(session) = &self.session else {
            return;
        };
        self.transcript.begin(&entry);
        self.started = Some(Instant::now());
        if let Err(e) = session.execute(&wire) {
            self.transcript.output(&format!("{e}\n"), true);
            self.transcript.done(Status::Error, Default::default());
            self.started = None;
        }
        self.update_hint(cx);
        cx.notify();
    }

    /// Ctrl+C: the running entry interrupted; else the lines being typed
    /// dropped.
    pub fn interrupt(&mut self, cx: &mut Context<Self>) {
        if self.transcript.running() {
            self.queue.clear();
            if let Some(session) = &self.session {
                if let Err(e) = session.interrupt() {
                    self.transcript.note(&format!("Could not interrupt: {e}"));
                }
            }
        } else {
            self.pending.clear();
            self.history.reset();
            self.input.update(cx, |i, cx| i.set_text_at_end("", cx));
        }
        cx.notify();
    }

    /// Ends the process (and what it started) and starts a new one.
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        self._pump = None;
        if let Some(mut session) = self.session.take() {
            session.kill();
        }
        self.queue.clear();
        self.asked = false;
        self.started = None;
        if self.transcript.running() {
            self.transcript
                .done(Status::Interrupted, Default::default());
        }
        self.transcript.note(RESTARTED);
        self.stick = true;
        self.start(cx);
    }

    /// The tab went: the process with it.
    pub fn stop(&mut self) {
        self._pump = None;
        if let Some(mut session) = self.session.take() {
            session.kill();
        }
    }

    fn copy_or_interrupt(&mut self, _: &InputCopy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.input.read(cx).has_selection() {
            cx.stop_propagation();
            self.interrupt(cx);
        }
    }

    fn on_interrupt(&mut self, _: &PythonConsoleInterrupt, _: &mut Window, cx: &mut Context<Self>) {
        self.interrupt(cx);
    }

    fn on_restart(&mut self, _: &PythonConsoleRestart, _: &mut Window, cx: &mut Context<Self>) {
        self.restart(cx);
    }

    /// F#'s ids act on the focused console as Python's do.
    fn on_fsharp_interrupt(
        &mut self,
        _: &FsharpInteractiveInterrupt,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.interrupt(cx);
    }

    fn on_fsharp_restart(
        &mut self,
        _: &FsharpInteractiveRestart,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.restart(cx);
    }

    /// The text typed so far, the field's line last.
    fn typed(&self, cx: &App) -> String {
        let mut all = self.pending.clone();
        all.push(self.input.read(cx).text().to_string());
        all.join("\n")
    }

    /// Puts an entry of the history back: its lines but the last above the
    /// field, the last in it.
    fn show_entry(&mut self, entry: &str, cx: &mut Context<Self>) {
        let mut lines: Vec<String> = entry.split('\n').map(str::to_string).collect();
        let last = lines.pop().unwrap_or_default();
        self.pending = lines;
        self.input.update(cx, |i, cx| i.set_text_at_end(&last, cx));
        self.follow_end();
        cx.notify();
    }

    fn up(&mut self, _: &PopupUp, _: &mut Window, cx: &mut Context<Self>) {
        if self.asked {
            return;
        }
        let current = self.typed(cx);
        if let Some(entry) = self.history.up(&current) {
            self.show_entry(&entry, cx);
        }
    }

    fn down(&mut self, _: &PopupDown, _: &mut Window, cx: &mut Context<Self>) {
        if self.asked {
            return;
        }
        if let Some(entry) = self.history.down() {
            self.show_entry(&entry, cx);
        }
    }

    /// A block's "rerun": its input again, as a new block.
    fn rerun(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(Item::Block(b)) = self.transcript.items.get(index) {
            let input = b.input.clone();
            self.send(input, None, cx);
        }
    }

    /// A line of code highlighted, in the editor's colours (cached).
    fn code(&mut self, line: &str, theme: &Theme, cx: &App) -> (SharedString, Vec<TextRun>) {
        if self.code_theme != theme.name || self.code.len() > 2048 {
            self.code.clear();
            self.code_theme = theme.name.clone();
        }
        if let Some(found) = self.code.get(line) {
            return found.clone();
        }
        let spans: Vec<(std::ops::Range<usize>, &'static str)> = self
            .highlighter
            .highlight(self.language.highlight, line.as_bytes())
            .into_iter()
            .map(|s| (s.range, s.attribute))
            .collect();
        let (text, runs) = styled_line(line, &spans, theme, cx);
        let made = (SharedString::from(text), runs);
        self.code.insert(line.to_string(), made.clone());
        made
    }

    /// The bottom band grew or shrank: the list goes back to its end.
    fn follow_end(&mut self) {
        self.stick = true;
        self.drawn = usize::MAX;
    }

    fn follow_rows(&mut self, count: usize, at_bottom: bool) -> bool {
        let moved = count != self.drawn && (self.stick || at_bottom);
        if count != self.drawn {
            self.stick = false;
            self.drawn = count;
        }
        moved
    }
}

impl Render for ReplView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = lines(&self.transcript.items);
        let body = if Skin::current(cx) == Skin::Tui {
            self.render_tui(rows, window, cx)
        } else {
            self.render_fleet(rows, window, cx)
        };
        let input = self.input.clone();
        div()
            .id("repl-console")
            .key_context("ReplConsole")
            .track_focus(&self.focus_handle)
            .capture_action(cx.listener(Self::copy_or_interrupt))
            .on_action(cx.listener(Self::on_interrupt))
            .on_action(cx.listener(Self::on_restart))
            .on_action(cx.listener(Self::on_fsharp_interrupt))
            .on_action(cx.listener(Self::on_fsharp_restart))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_click(move |_, window, cx| {
                let handle = input.read(cx).focus_handle(cx);
                handle.focus(window, cx);
            })
            .size_full()
            .relative()
            .overflow_hidden()
            .child(body)
    }
}

impl ReplView {
    /// The band's link at the right: Restart (estimate).
    fn restart_link(&self, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
        div()
            .id("repl-restart")
            .cursor_pointer()
            .text_color(theme.link)
            .child(RESTART)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.restart(cx);
            }))
            .into_any_element()
    }

    fn render_fleet(
        &mut self,
        rows: Vec<Line>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let (font_size, line_height) = m.terminal_text(&cx.global::<AppSettings>().settings);
        let offset = self.scroll.offset().y;
        let max = self.scroll.max_offset().y;
        let at_bottom = f32::from(max) <= 0. || f32::from(offset) <= -f32::from(max) + 1.;
        if self.follow_rows(rows.len(), at_bottom) {
            self.scroll.scroll_to_bottom();
        }
        let mut children: Vec<AnyElement> = Vec::new();
        // An entry's input lines on one band.
        let mut band: Vec<(String, bool)> = Vec::new();
        let flush = |band: &mut Vec<(String, bool)>,
                     children: &mut Vec<AnyElement>,
                     this: &mut ReplView,
                     cx: &mut Context<ReplView>| {
            if band.is_empty() {
                return;
            }
            let rows: Vec<AnyElement> = band
                .drain(..)
                .map(|(text, first)| {
                    let (code, runs) = this.code(&text, &theme, cx);
                    let mut row = div()
                        .relative()
                        .h(px(line_height))
                        .pl(px(m.console_block_code_x))
                        .pr(px(m.console_pad_right))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(StyledText::new(code).with_runs(runs));
                    if first {
                        row = row.child(
                            div()
                                .absolute()
                                .left(px(m.console_prompt_x))
                                .top(px((line_height - m.icon_size) / 2.))
                                .child(icon(
                                    "expui/general/chevronRight",
                                    m.icon_size,
                                    theme.text_tertiary,
                                )),
                        );
                    }
                    row.into_any_element()
                })
                .collect();
            let pad = ((m.console_block_input - line_height) / 2.).max(0.);
            children.push(
                div()
                    .flex_shrink_0()
                    .py(px(pad))
                    .rounded(px(m.console_block_radius))
                    .bg(theme.background_secondary)
                    .flex()
                    .flex_col()
                    .children(rows)
                    .into_any_element(),
            );
        };
        for row in rows {
            if let Line::Input { text, first } = row {
                band.push((text, first));
                continue;
            }
            flush(&mut band, &mut children, self, cx);
            match row {
                Line::Input { .. } => {}
                Line::Said(text) => children.push(
                    div()
                        .min_h(px(line_height))
                        .flex_shrink_0()
                        .pl(px(m.console_pad_x))
                        .pr(px(m.console_pad_right))
                        .text_color(theme.text_secondary)
                        .child(SharedString::from(text))
                        .into_any_element(),
                ),
                Line::Rule => children.push(
                    div()
                        .flex_shrink_0()
                        .h(px(m.console_block_rule))
                        .bg(theme.separator)
                        .into_any_element(),
                ),
                Line::Output(r) => children.push(
                    div()
                        .min_h(px(line_height))
                        .flex_shrink_0()
                        .pl(px(m.console_pad_x))
                        .pr(px(m.console_pad_right))
                        .text_color(row_color(&r, &theme))
                        .child(SharedString::from(r.text))
                        .into_any_element(),
                ),
                Line::Meta(index, elapsed) => children.push(
                    div()
                        .flex_shrink_0()
                        .h(px(m.console_block_meta))
                        .flex()
                        .justify_end()
                        .gap(px(m.console_block_meta_gap))
                        .pr(px(m.console_block_meta_right))
                        .font_family(theme.ui_font.clone())
                        .text_size(px(m.ui_font_size))
                        .line_height(px(m.console_block_row))
                        .child(
                            div()
                                .italic()
                                .text_color(theme.text_tertiary)
                                .child(SharedString::from(elapsed)),
                        )
                        .child(
                            div()
                                .id(ElementId::NamedInteger("repl-rerun".into(), index as u64))
                                .cursor_pointer()
                                .text_color(theme.link)
                                .child(RERUN)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.rerun(index, cx);
                                })),
                        )
                        .into_any_element(),
                ),
            }
        }
        flush(&mut band, &mut children, self, cx);
        // The bottom band: the lines typed so far, then the field.
        let pending = self.pending.clone();
        let typed = pending.len() as f32 * line_height;
        let band_height = m.console_input_height + typed;
        let first_top = m.console_prompt_centre - line_height / 2.;
        let prompt_top = m.console_prompt_centre - m.icon_size / 2.;
        let mut input_band = div()
            .flex_shrink_0()
            .h(px(band_height))
            .relative()
            .bg(theme.background_secondary)
            .font_family(theme.mono_font.clone())
            .text_size(px(font_size))
            .line_height(px(line_height))
            .child(
                div()
                    .absolute()
                    .left(px(m.console_prompt_x))
                    .top(px(prompt_top))
                    .child(icon(
                        "expui/general/chevronRight",
                        m.icon_size,
                        theme.text_tertiary,
                    )),
            );
        for (i, text) in pending.iter().enumerate() {
            let (code, runs) = self.code(text, &theme, cx);
            input_band = input_band.child(
                div()
                    .absolute()
                    .left(px(m.console_pad_x))
                    .right(px(m.console_pad_right))
                    .top(px(first_top + i as f32 * line_height))
                    .h(px(line_height))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(StyledText::new(code).with_runs(runs)),
            );
        }
        input_band = input_band
            .child(
                div()
                    .absolute()
                    .left(px(m.console_pad_x))
                    .right(px(m.console_pad_right))
                    .top(px(first_top + typed))
                    .h(px(line_height))
                    .child(self.input.clone()),
            )
            .child(
                div()
                    .absolute()
                    .right(px(m.console_block_meta_right))
                    .bottom(px(m.console_block_meta_right))
                    .font_family(theme.ui_font.clone())
                    .text_size(px(m.ui_font_size))
                    .child(self.restart_link(cx, &theme)),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("repl-output")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .font_family(theme.mono_font.clone())
                    .text_size(px(font_size))
                    .line_height(px(line_height))
                    .flex()
                    .flex_col()
                    .children(children),
            )
            .child(input_band)
            .into_any_element()
    }

    /// The tui skin: whole rows; an entry's input as `› code` (`  code` on
    /// its further lines) on the band's colour, its output, `3ms  rerun` at
    /// the right; a rule with Restart in it, the lines being typed, and the
    /// field as the last row.
    fn render_tui(
        &mut self,
        rows: Vec<Line>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.tui_bars.clear();
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let (cols, grid_rows) = self.tui_grid.get();
        let pending = self.pending.clone();
        let visible = grid_rows.saturating_sub(2 + pending.len());
        let total = rows.len();
        let max_top = total.saturating_sub(visible);
        let was_at_bottom = self.tui_scroll.top + visible >= self.drawn;
        if self.follow_rows(total, was_at_bottom) {
            self.tui_scroll.top = max_top;
        }
        self.tui_scroll.top = self.tui_scroll.top.min(max_top);
        let top = self.tui_scroll.top;
        let code_row =
            |this: &mut ReplView, text: &str, lead: &'static str, cx: &mut Context<ReplView>| {
                let (code, runs) = this.code(text, &theme, cx);
                div()
                    .h(px(cell.h))
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .w(cell.cols(cols))
                    .flex()
                    .bg(theme.background_secondary)
                    .child(
                        div()
                            .flex_shrink_0()
                            .w(cell.cols(2))
                            .text_color(theme.text_tertiary)
                            .child(lead),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(StyledText::new(code).with_runs(runs)),
                    )
                    .into_any_element()
            };
        let mut out: Vec<AnyElement> = Vec::new();
        for row in rows.into_iter().skip(top).take(visible) {
            let line = div()
                .h(px(cell.h))
                .flex_shrink_0()
                .whitespace_nowrap()
                .overflow_hidden();
            let el = match row {
                Line::Said(text) => line
                    .text_color(theme.text_secondary)
                    .child(SharedString::from(skin::fit_text(&text, cols)))
                    .into_any_element(),
                Line::Rule => line
                    .child(skin::rule(cell, cols, theme.separator, m))
                    .into_any_element(),
                Line::Input { text, first } => {
                    code_row(self, &text, if first { "›" } else { " " }, cx)
                }
                Line::Output(r) => line
                    .text_color(row_color(&r, &theme))
                    .child(SharedString::from(skin::fit_text(&r.text, cols)))
                    .into_any_element(),
                Line::Meta(index, elapsed) => {
                    let width = elapsed.chars().count() + 2 + RERUN.len();
                    let pad = cols.saturating_sub(width + 1);
                    line.flex()
                        .child(
                            div()
                                .text_color(theme.text_tertiary)
                                .child(SharedString::from(format!(
                                    "{}{elapsed}  ",
                                    " ".repeat(pad)
                                ))),
                        )
                        .child(
                            div()
                                .id(ElementId::NamedInteger("repl-rerun".into(), index as u64))
                                .w(cell.cols(RERUN.len()))
                                .cursor_pointer()
                                .text_color(theme.link)
                                .child(RERUN)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.rerun(index, cx);
                                })),
                        )
                        .into_any_element()
                }
            };
            out.push(el);
        }
        let output = tui_list(
            "repl-output",
            &cx.entity(),
            |this: &mut ReplView| &mut this.tui_scroll,
            top,
            total,
            cols,
            visible,
            div().flex().flex_col().children(out).into_any_element(),
            cell,
            &self.tui_bars,
        );
        let mut typed: Vec<AnyElement> = Vec::new();
        for (i, text) in pending.iter().enumerate() {
            typed.push(code_row(self, text, if i == 0 { "›" } else { " " }, cx));
        }
        let strip = vec![div()
            .id("repl-restart")
            .px(cell.cols(1))
            .cursor_pointer()
            .text_color(theme.link)
            .child(RESTART)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.restart(cx);
            }))
            .into_any_element()];
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font_family(theme.mono_font.clone())
            .text_size(px(cell.font_size))
            .line_height(px(cell.h))
            .child(skin::measure(cell, &self.tui_grid))
            .child(output)
            .child(skin::section(
                cell,
                cols,
                strip,
                theme.border,
                theme.island_background,
                m,
            ))
            .children(typed)
            .child(
                div()
                    .h(px(cell.h))
                    .w(cell.cols(cols))
                    .flex_shrink_0()
                    .bg(theme.input_bg)
                    .flex()
                    // The field's text in the column of the entries' code
                    // (`› code`) and of the lines typed above it: two
                    // cells, the first holding `›` on an entry's first
                    // line.
                    .child(
                        div()
                            .w(cell.cols(2))
                            .flex_shrink_0()
                            .text_color(theme.input_focus_border)
                            .when(pending.is_empty(), |d| d.child("›")),
                    )
                    .child(div().flex_1().min_w_0().child(self.input.clone())),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_transcript_as_rows() {
        let mut t = Transcript::default();
        t.banner("Python 3.13\n/usr/bin/python3");
        t.begin("def f():\n    return 1\n");
        t.done(Status::Ok, Duration::from_millis(2));
        t.begin("f()");
        t.output("1\n", false);
        t.done(Status::Ok, Duration::from_millis(1));
        t.exited(Some(0));
        let rows = lines(&t.items);
        assert_eq!(
            rows,
            vec![
                Line::Said("Python 3.13".into()),
                Line::Said("/usr/bin/python3".into()),
                Line::Rule,
                Line::Input {
                    text: "def f():".into(),
                    first: true
                },
                Line::Input {
                    text: "    return 1".into(),
                    first: false
                },
                Line::Meta(1, "2ms".into()),
                Line::Rule,
                Line::Input {
                    text: "f()".into(),
                    first: true
                },
                Line::Output(Row {
                    text: "1".into(),
                    error: false,
                    asked: false
                }),
                Line::Meta(2, "1ms".into()),
                Line::Said("Process finished with exit code 0".into()),
            ]
        );
    }
}
