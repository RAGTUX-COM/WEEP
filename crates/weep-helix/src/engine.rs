//! The state machine: [`Helix`] holds what every view shares (registers,
//! the keymaps, the options, a macro being recorded), [`HelixView`] what an
//! editor view has of its own (its mode, its selections, the keys pending,
//! a prompt, the jumplist). [`Helix::feed`] takes one key, acts on every
//! selection over the view's [`Buffer`], and says whether it took the key
//! and what the app is to do, in weep-vim's [`Effect`]s.
//!
//! The selections are the view's own ([`Range`]s, Helix's gap indices) and
//! are written to weep-text's [`Cursor`] after each key, where the app
//! draws them; in insert mode the cursor's carets are the truth, so typing,
//! completion and the IME work on them as they do without the mode.

use crate::keymap::{Binding, Keymaps, Menu};
use crate::prompt::Prompt;
use crate::text::{self, normalize, Range};
use std::collections::HashMap;
use std::ops::Range as Span;
use std::time::{Duration, Instant};
use weep_text::{Buffer, Cursor, Edit, Selection, TextEditor};
use weep_vim::{CaretShape, CommandLineView, Effect, Key, KeyCode, Outcome, Viewport};

/// What the tree gives the engine, in char ranges: the app answers from
/// its syntax tree and symbols.
pub trait Syntax {
    /// The smallest node strictly larger than `range` (`Alt-o`).
    fn expand(&self, range: Span<usize>) -> Option<Span<usize>>;
    /// The child of the node `range` is that holds `at` (`Alt-i`).
    fn shrink(&self, range: Span<usize>, at: usize) -> Option<Span<usize>>;
    /// The node after (or before) the node `range` is, in its parent
    /// (`Alt-n`, `Alt-p`).
    fn sibling(&self, range: Span<usize>, next: bool) -> Option<Span<usize>>;
    /// Every object of a kind in the text, in text order.
    fn objects(&self, kind: ObjectKind) -> Vec<Span<usize>>;
    /// The named nodes beside the node `range` lies in, itself among
    /// them, in text order (`Alt-a`).
    fn siblings(&self, _range: Span<usize>) -> Vec<Span<usize>> {
        Vec::new()
    }
    /// The named children of the node `range` is (`Alt-I`).
    fn children(&self, _range: Span<usize>) -> Vec<Span<usize>> {
        Vec::new()
    }
    /// What `mi` takes of the objects of a kind, in text order: a pair's
    /// key and its value, an element's content, a test's body.
    fn objects_inside(&self, _kind: ObjectKind) -> Vec<Span<usize>> {
        Vec::new()
    }
}

/// The objects a tree names (`mf`, `mt`, `mc`; `]f`, `]t`, `]c`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectKind {
    Function,
    Class,
    Comment,
    /// A test (`mT`, `]T`).
    Test,
    /// A data structure's entry: a pair, a list's element (`me`, `]e`).
    Entry,
    /// An XML or HTML element (`mx`, `]x`).
    Element,
}

/// The most text one key makes (in bytes): a count of up to a million may
/// ask for far more than any memory holds. Refused in words, not cut.
pub const MAX_MADE: usize = 16 * 1024 * 1024;
/// The most selections a count makes (`o`, `C`).
pub const MAX_COUNTED: usize = 100_000;
/// The longest one key replays a macro or an insert, or steps through
/// matches. The app gives the shell keys the same time.
pub const KEY_TIME: Duration = Duration::from_secs(10);

/// Why a shell command gave nothing ([`Context::shell`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellError {
    /// It failed: what `$` drops a selection for.
    Failed(String),
    /// The key's time ran out: nothing more is run for it.
    OutOfTime(String),
}

impl ShellError {
    pub fn message(self) -> String {
        match self {
            ShellError::Failed(m) | ShellError::OutOfTime(m) => m,
        }
    }
}

/// What of the tree a key may ask ([`Helix::wants_syntax`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wants {
    /// The nodes: expand, shrink, siblings, tests, entries, elements.
    pub nodes: bool,
    pub functions: bool,
    pub classes: bool,
    pub comments: bool,
}

impl Wants {
    const ALL: Wants = Wants {
        nodes: true,
        functions: true,
        classes: true,
        comments: true,
    };

    pub fn any(self) -> bool {
        self != Wants::default()
    }

    fn and(self, other: Wants) -> Wants {
        Wants {
            nodes: self.nodes || other.nodes,
            functions: self.functions || other.functions,
            classes: self.classes || other.classes,
            comments: self.comments || other.comments,
        }
    }

    /// What `mi` and `ma` need for the object `name`.
    fn object(name: char) -> Wants {
        Wants {
            nodes: matches!(name, 'T' | 'e' | 'x'),
            functions: name == 'f',
            classes: name == 't',
            comments: name == 'c',
        }
    }

    fn command(name: &str) -> Wants {
        const NODES: [&str; 6] = [
            "_test",
            "_entry",
            "_xml_element",
            "_sibling",
            "_siblings",
            "_children",
        ];
        Wants {
            nodes: NODES.iter().any(|part| name.ends_with(part))
                || name.contains("parent_node")
                || matches!(name, "expand_selection" | "shrink_selection"),
            functions: name.ends_with("_function"),
            classes: name.ends_with("_class"),
            comments: name.ends_with("_comment"),
        }
    }
}

/// What the app tells the engine with each key.
#[derive(Clone, Copy, Default)]
pub struct Context<'a> {
    /// The document's path (`"%`, the jumplist).
    pub file: Option<&'a str>,
    pub viewport: Viewport,
    /// Reads the system clipboard (`"+`, `"*`, Space `p`).
    pub clipboard: Option<&'a dyn Fn() -> Option<String>>,
    /// Typing in insert mode with the editor's auto-pairs and indenter.
    pub auto_pairs: bool,
    pub indenter: bool,
    /// Runs a shell command line with the text on its standard input
    /// (`|`, `!`, `$`, `:pipe`, `:sh`): its output, or the message of a
    /// command that failed.
    #[allow(clippy::type_complexity)]
    pub shell: Option<&'a dyn Fn(&str, &str) -> Result<String, ShellError>>,
    pub syntax: Option<&'a dyn Syntax>,
    /// The runs of rows changed against the file's version control
    /// (`mg`, `]g`, `[g`): each a span of rows, an empty one where rows
    /// were deleted. None with no such status at hand.
    pub changes: Option<&'a [Span<usize>]>,
    /// With soft wrap on: the offset `rows` display rows from an offset in
    /// a text (down when positive), keeping to the display column given
    /// (None: the offset's own), and that column (`j`, `k`). None, or a
    /// None answer (the text is not the one laid out, as when a macro
    /// changed it): text lines.
    #[allow(clippy::type_complexity)]
    pub visual: Option<&'a dyn Fn(&Buffer, usize, isize, Option<usize>) -> Option<(usize, usize)>>,
    /// What the prompt's Tab completes from: the files of a folder, the
    /// themes.
    pub complete: Option<&'a dyn Completions>,
}

/// What only the app knows of the prompt's completions.
pub trait Completions {
    /// The entries of the folder `dir` names (as typed: relative to the
    /// workspace, `~`): each name, and whether it is a folder.
    fn entries(&self, dir: &str) -> Vec<(String, bool)>;
    /// The themes `:theme` takes.
    fn themes(&self) -> Vec<String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Select,
    Insert,
}

/// The options `:set` and a config's `[editor]` change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// `auto-info`: the popup of a pending key's continuations.
    pub auto_info: bool,
    pub scrolloff: usize,
    /// `search.smart-case`, `search.wrap-around`.
    pub smart_case: bool,
    pub wrap_around: bool,
    /// `text-width`: where `:reflow` wraps.
    pub text_width: usize,
    /// `line-number = "relative"`.
    pub relative_number: bool,
    /// `cursor-shape`'s `normal`, `insert` and `select`.
    pub shape_normal: CaretShape,
    pub shape_insert: CaretShape,
    pub shape_select: CaretShape,
    /// `jump-label-alphabet`: the chars `gw`'s labels are made of.
    pub jump_alphabet: String,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            auto_info: true,
            scrolloff: 5,
            smart_case: true,
            wrap_around: true,
            text_width: 80,
            relative_number: false,
            shape_normal: CaretShape::Block,
            shape_insert: CaretShape::Bar,
            shape_select: CaretShape::Underline,
            jump_alphabet: "abcdefghijklmnopqrstuvwxyz".to_string(),
        }
    }
}

/// The popup of a pending key: its title and the keys that may follow,
/// each with what it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub title: String,
    pub rows: Vec<(String, String)>,
}

/// A key the engine waits for after a command (`f`, `r`, `"`, `ms`, `mi`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wait {
    Find {
        forward: bool,
        till: bool,
        extend: bool,
    },
    Replace,
    Register,
    InsertRegister,
    SurroundAdd,
    SurroundReplaceFrom,
    SurroundReplaceTo(char),
    SurroundDelete,
    TextObject {
        around: bool,
    },
    /// `gw`: a label's first char, then (with it) its second.
    Jump {
        first: Option<char>,
        extend: bool,
    },
}

/// What `Alt-.` repeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Motion {
    Find { ch: char, forward: bool, till: bool },
    Object { around: bool, name: char },
    Command(usize),
}

#[derive(Clone, Debug)]
pub(crate) struct InsertState {
    /// The undo depth when insert mode began: one step on leaving.
    pub depth: usize,
    /// The other end of each caret's selection (`i`: its end, `a`: its
    /// start), in text order, moved through the edits; None for a caret
    /// with no selection behind it (`o`, `c`, `I`, `A`).
    pub anchors: Vec<Option<usize>>,
    /// `a`: the anchors are before their carets.
    pub append: bool,
    pub version: u64,
    /// What was done in it, for `.`, and the command that began it.
    pub steps: Vec<Step>,
    pub command: Option<usize>,
    /// Which insert of the view's this is: a binding that leaves insert
    /// mode and begins another is no step of the new one.
    pub serial: u64,
}

/// One thing done in insert mode, as `.` does it again: what a key came to,
/// not the key, so a key held for a longer binding, or a register's name,
/// is never read a second time.
#[derive(Clone, Debug)]
pub(crate) enum Step {
    Type(char),
    Run(Binding),
    Register(char),
}

/// What every view shares: one per app.
#[derive(Clone, Debug, Default)]
pub struct Helix {
    pub options: Options,
    pub(crate) registers: HashMap<char, Vec<String>>,
    /// The values last written to the system clipboard: a paste of the
    /// same text gives each selection its own again.
    pub(crate) clipboard_values: Vec<String>,
    pub(crate) keymaps: Keymaps,
    pub(crate) recording: Option<(char, Vec<Key>)>,
    pub(crate) replaying: usize,
    pub(crate) history: HashMap<char, Vec<String>>,
    /// The last insert: the command that began it and what was done in it.
    pub(crate) last_insert: Option<(usize, Vec<Step>)>,
    /// The two files last changed, the latest first (`gm`).
    pub(crate) modified: [Option<String>; 2],
}

/// The prompt's completions: each with what it does, and the one Tab is on.
pub type Listing = (Vec<(String, String)>, Option<usize>);

/// One editor view's state.
#[derive(Clone, Debug)]
pub struct HelixView {
    pub(crate) mode: Mode,
    pub(crate) sel: Vec<Range>,
    pub(crate) primary: usize,
    /// The cursor as the last key left it: one that differs now (both
    /// caught up with the buffer) was moved by the app (a click, a drag, a
    /// jump, an undo of its own).
    pub(crate) rendered: Option<Cursor>,
    /// The buffer's version `sel`, the prompt's selections and the labels
    /// are of: moved through what was edited since at the next key. None:
    /// the selections were given from outside.
    pub(crate) seen: Option<u64>,
    /// The same for the jumplist and the last modification.
    pub(crate) places_seen: Option<u64>,
    /// Counts the inserts begun.
    pub(crate) inserts: u64,
    /// The selections were set from outside: the cursor is not asked.
    pub(crate) pinned: bool,
    /// The keys typed of a command not yet complete, as shown.
    pub(crate) typed: Vec<Key>,
    /// The path into the keymap so far.
    pub(crate) path: Vec<Key>,
    /// A sticky menu (`Z`): where the path starts again after a command.
    pub(crate) sticky: Vec<Key>,
    pub(crate) count: Option<usize>,
    pub(crate) register: Option<char>,
    pub(crate) wait: Option<Wait>,
    pub(crate) prompt: Option<Prompt>,
    pub(crate) insert: Option<InsertState>,
    pub(crate) jumps: Vec<(String, Vec<Range>, usize)>,
    pub(crate) jump_at: usize,
    pub(crate) last_motion: Option<Motion>,
    pub(crate) last_modification: Option<usize>,
    /// What `Alt-o` grew: the selections before, their primary, and after.
    #[allow(clippy::type_complexity)]
    pub(crate) expanded: Vec<(Vec<Range>, usize, Vec<Range>)>,
    /// The search register's matches are lit (after `/`, `n`, `*`).
    pub(crate) preview: Vec<Span<usize>>,
    /// `gw`'s labels while it waits: each word's range and its two chars.
    pub(crate) labels: Vec<(Span<usize>, [char; 2])>,
}

impl Default for HelixView {
    fn default() -> Self {
        HelixView {
            mode: Mode::Normal,
            sel: vec![Range::point(0)],
            primary: 0,
            rendered: None,
            seen: None,
            places_seen: None,
            inserts: 0,
            pinned: false,
            typed: Vec::new(),
            path: Vec::new(),
            sticky: Vec::new(),
            count: None,
            register: None,
            wait: None,
            prompt: None,
            insert: None,
            jumps: Vec::new(),
            jump_at: 0,
            last_motion: None,
            last_modification: None,
            expanded: Vec::new(),
            preview: Vec::new(),
            labels: Vec::new(),
        }
    }
}

impl HelixView {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The mode in weep-vim's terms, for an app that routes keys by them:
    /// select mode is a visual mode, an open prompt the command line.
    pub fn vim_mode(&self) -> weep_vim::Mode {
        if self.prompt.is_some() {
            return weep_vim::Mode::CommandLine;
        }
        match self.mode {
            Mode::Normal => weep_vim::Mode::Normal,
            Mode::Select => weep_vim::Mode::Visual(weep_vim::VisualKind::Char),
            Mode::Insert => weep_vim::Mode::Insert,
        }
    }

    /// The mode's word as Helix's status line writes it.
    pub fn mode_name(&self) -> &'static str {
        match self.mode {
            Mode::Normal => "NOR",
            Mode::Select => "SEL",
            Mode::Insert => "INS",
        }
    }

    /// The count, register and keys typed of a command not yet complete.
    pub fn pending_keys(&self) -> String {
        let mut s = String::new();
        if let Some(r) = self.register {
            s.push('"');
            s.push(r);
        }
        if let Some(c) = self.count {
            s.push_str(&c.to_string());
        }
        for k in &self.typed {
            s.push_str(&crate::keymap::key_name(k));
        }
        s
    }

    /// Replaces the selections (tests, an app restoring a view): taken as
    /// given at the next key.
    pub fn set_selections(&mut self, ranges: Vec<Range>, primary: usize) {
        let (sel, primary) = normalize(ranges, primary);
        self.sel = sel;
        self.primary = primary;
        self.pinned = true;
        self.seen = None;
    }

    /// The selections, in text order, and which is the primary.
    pub fn selections(&self) -> (&[Range], usize) {
        (&self.sel, self.primary)
    }

    /// The char each block cursor stands on, in text order (normal and
    /// select mode; insert mode's carets are the cursor's).
    pub fn carets(&self, buffer: &Buffer, cursor: &Cursor) -> Vec<usize> {
        match self.mode {
            Mode::Insert => cursor.selections().iter().map(|s| s.head).collect(),
            _ => self
                .now(buffer, cursor)
                .0
                .iter()
                .map(|r| r.cursor(buffer))
                .collect(),
        }
    }

    /// The primary selection's cursor now ([`HelixView::carets`]).
    pub fn cursor(&self, buffer: &Buffer, cursor: &Cursor) -> usize {
        if self.mode == Mode::Insert {
            return cursor.cursor();
        }
        let (ranges, primary) = self.now(buffer, cursor);
        ranges[primary].cursor(buffer)
    }

    /// The selections as they stand now, in `buffer`'s text, and the
    /// primary's place: the view's own while `cursor` (caught up with the
    /// buffer) is where the last key left it, moved through what was edited
    /// since; else the cursor's, which the app has moved. The next key
    /// starts from these, and between keys they are what is drawn.
    fn now(&self, buffer: &Buffer, cursor: &Cursor) -> (Vec<Range>, usize) {
        let len = buffer.len_chars();
        let apps = !self.pinned
            && !self.rendered.as_ref().is_some_and(|r| {
                let mut r = r.clone();
                r.sync(buffer);
                r.selections() == cursor.selections()
            });
        let (ranges, primary) = if apps {
            let ranges = cursor
                .selections()
                .iter()
                .map(|s| Range::new(s.anchor, s.head))
                .collect();
            (ranges, cursor.primary_order())
        } else {
            let mut ranges = self.sel.clone();
            move_ranges(&mut ranges, &edits_since(buffer, self.seen));
            (ranges, self.primary)
        };
        let ranges = ranges
            .into_iter()
            .map(|r: Range| r.clamped(len).widened(buffer))
            .collect();
        normalize(ranges, primary)
    }

    /// Whether insert mode holds keys a longer binding may take (`j` of
    /// `jk`), which are not in the text yet ([`Helix::flush`]).
    pub fn holds_keys(&self) -> bool {
        self.mode == Mode::Insert && self.prompt.is_none() && !self.path.is_empty()
    }

    /// The prompt while one is open (`:`, `/`, `?`, and the regex and
    /// shell prompts with their names as the prefix).
    pub fn command_line(&self) -> Option<CommandLineView> {
        self.prompt.as_ref().map(|p| CommandLineView {
            prefix: p.kind.prefix_char(),
            text: format!("{}{}", p.kind.label(), p.text.iter().collect::<String>()),
            caret: p.kind.label().chars().count() + p.caret,
            prompt: false,
        })
    }

    /// The matches lit while a search is typed.
    pub fn preview(&self) -> Vec<Span<usize>> {
        self.preview.clone()
    }

    /// `gw`'s labels while it waits for one: the char offset each is drawn
    /// at, over the text, and its chars (the two of a label, or the second
    /// alone, a char on, once the first is typed).
    pub fn jump_labels(&self, buffer: &Buffer) -> Vec<(usize, String)> {
        let edits = edits_since(buffer, self.seen);
        let at = |r: &Span<usize>| moved_start(r.start, &edits);
        match self.wait {
            Some(Wait::Jump { first: None, .. }) => self
                .labels
                .iter()
                .map(|(r, l)| (at(r), l.iter().collect()))
                .collect(),
            Some(Wait::Jump { first: Some(c), .. }) => self
                .labels
                .iter()
                .filter(|(_, l)| l[0] == c)
                .map(|(r, l)| (at(r) + 1, l[1].to_string()))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The prompt's completions while it has some: the rows (what Tab
    /// puts in, what it is) and the one Tab is on.
    pub fn completions(&self) -> Option<Listing> {
        let p = self.prompt.as_ref()?;
        (!p.items.is_empty()).then(|| {
            (
                p.items
                    .iter()
                    .map(|i| (i.shown.clone(), i.doc.clone()))
                    .collect(),
                p.picked,
            )
        })
    }
}

impl Helix {
    pub fn new() -> Self {
        Self::default()
    }

    /// The register a macro is being recorded into.
    pub fn recording(&self) -> Option<char> {
        self.recording.as_ref().map(|(c, _)| *c)
    }

    pub fn register(&self, name: char) -> Option<&[String]> {
        self.registers.get(&name).map(Vec::as_slice)
    }

    /// The caret a mode draws (`cursor-shape`).
    pub fn caret_shape(&self, view: &HelixView) -> CaretShape {
        match view.mode {
            Mode::Normal => {
                if view.wait == Some(Wait::Replace) {
                    CaretShape::Underline
                } else {
                    self.options.shape_normal
                }
            }
            Mode::Insert => self.options.shape_insert,
            Mode::Select => self.options.shape_select,
        }
    }

    /// The popup of the keys pending: a menu's continuations, or what a
    /// waiting command takes. None with `auto-info` off or nothing pending.
    pub fn info(&self, view: &HelixView) -> Option<Info> {
        if !self.options.auto_info {
            return None;
        }
        match view.wait {
            Some(Wait::TextObject { around }) => {
                return Some(crate::commands::object_info(around));
            }
            Some(Wait::Register | Wait::InsertRegister) => {
                let mut rows: Vec<(String, String)> = self
                    .registers
                    .iter()
                    .filter(|(_, v)| !v.is_empty())
                    .map(|(k, v)| {
                        let first: String = v[0].chars().take(40).collect();
                        (k.to_string(), first.replace('\n', "⏎"))
                    })
                    .collect();
                rows.sort();
                return Some(Info {
                    title: "Registers".to_string(),
                    rows,
                });
            }
            _ => {}
        }
        if view.path.is_empty() {
            return None;
        }
        let menu = self.keymaps.menu_at(view.mode, &view.path)?;
        Some(menu.info())
    }

    /// Takes one key for `view`, acting on `cursor` over `buffer`.
    pub fn feed(
        &mut self,
        view: &mut HelixView,
        buffer: &mut Buffer,
        cursor: &mut Cursor,
        ctx: &Context,
        key: Key,
    ) -> Outcome {
        cursor.sync(buffer);
        let mut ex = Exec::new(self, view, buffer, cursor, ctx);
        ex.observe();
        let version = ex.buf.version();
        let consumed = ex.key(key);
        ex.finish();
        let effects = ex.out;
        if buffer.version() != version {
            if let Some(file) = ctx.file {
                if self.modified[0].as_deref() != Some(file) {
                    self.modified[1] = self.modified[0].take();
                    self.modified[0] = Some(file.to_string());
                }
            }
        }
        Outcome { consumed, effects }
    }

    /// [`Helix::feed`] on a [`TextEditor`].
    pub fn feed_editor(
        &mut self,
        view: &mut HelixView,
        editor: &mut TextEditor,
        ctx: &Context,
        key: Key,
    ) -> Outcome {
        self.feed(view, &mut editor.buffer, &mut editor.cursor, ctx, key)
    }

    /// Keys in a row, the effects of them all.
    pub fn feed_keys(
        &mut self,
        view: &mut HelixView,
        editor: &mut TextEditor,
        ctx: &Context,
        keys: &[Key],
    ) -> Outcome {
        let mut all = Outcome::default();
        for &key in keys {
            let o = self.feed_editor(view, editor, ctx, key);
            all.consumed |= o.consumed;
            all.effects.extend(o.effects);
        }
        all
    }

    /// After the app changed the selection itself (a click, a drag): the
    /// view takes the cursor's selections as its own.
    pub fn observe(&mut self, view: &mut HelixView, buffer: &mut Buffer, cursor: &mut Cursor) {
        cursor.sync(buffer);
        let ctx = Context::default();
        let mut ex = Exec::new(self, view, buffer, cursor, &ctx);
        ex.observe();
        ex.finish();
    }

    /// Types the keys insert mode holds for a longer binding
    /// ([`HelixView::holds_keys`]). An app calls it before anything that goes
    /// round the engine (a chord of its own keymap, a save, a completion
    /// accepted, a click, the focus lost): Helix has no time limit on them,
    /// so nothing else would. Whether the text changed.
    pub fn flush(
        &mut self,
        view: &mut HelixView,
        buffer: &mut Buffer,
        cursor: &mut Cursor,
        ctx: &Context,
    ) -> bool {
        if !view.holds_keys() {
            return false;
        }
        cursor.sync(buffer);
        let version = buffer.version();
        let mut ex = Exec::new(self, view, buffer, cursor, ctx);
        ex.observe();
        ex.type_held();
        ex.finish();
        buffer.version() != version
    }

    /// Whether `key` may read the system clipboard (a paste from it, a
    /// register of it, a macro or a prompt's line that may): an app reads
    /// the clipboard before such a key only.
    pub fn wants_clipboard(&self, view: &HelixView, key: Key) -> bool {
        if matches!(view.register, Some('+' | '*')) || view.wait.is_some() {
            return true;
        }
        if view.prompt.is_some() {
            return key.is_enter() || key.is_ctrl('r');
        }
        let mut path = view.path.clone();
        path.push(key);
        fn reads(b: &Binding) -> bool {
            match b {
                Binding::Command(ix) => {
                    let name = crate::commands::COMMANDS[*ix].name;
                    name.contains("clipboard")
                        || matches!(
                            name,
                            "replay_macro" | "repeat_last_insert" | "insert_register"
                        )
                }
                Binding::Typable(line) => line.contains("clipboard"),
                Binding::Seq(_) | Binding::Macro(_) => true,
                Binding::Menu(_) => false,
            }
        }
        self.keymaps.lookup(view.mode, &path).is_some_and(reads)
    }

    /// What `key` may ask of the tree ([`Context::syntax`]): an app builds
    /// that before the key, and nothing for a key that asks nothing.
    pub fn wants_syntax(&self, view: &HelixView, key: Key) -> Wants {
        if view.prompt.is_some() {
            return Wants::default();
        }
        if let Some(wait) = view.wait {
            return match (wait, key.plain()) {
                (Wait::TextObject { .. }, Some(name)) => Wants::object(name),
                _ => Wants::default(),
            };
        }
        let mut path = view.path.clone();
        path.push(key);
        self.keymaps
            .lookup(view.mode, &path)
            .map_or(Wants::default(), |b| self.binding_wants(view, b))
    }

    fn binding_wants(&self, view: &HelixView, binding: &Binding) -> Wants {
        match binding {
            Binding::Command(ix) => match crate::commands::COMMANDS[*ix].name {
                "repeat_last_motion" => match view.last_motion {
                    Some(Motion::Object { name, .. }) => Wants::object(name),
                    Some(Motion::Command(ix)) => Wants::command(crate::commands::COMMANDS[ix].name),
                    _ => Wants::default(),
                },
                "repeat_last_insert" => self
                    .last_insert
                    .iter()
                    .flat_map(|(_, steps)| steps)
                    .filter_map(|s| match s {
                        Step::Run(b) => Some(self.binding_wants(view, b)),
                        _ => None,
                    })
                    .fold(Wants::default(), Wants::and),
                // The macro's keys are not read here.
                "replay_macro" => Wants::ALL,
                name => Wants::command(name),
            },
            Binding::Seq(list) => list
                .iter()
                .map(|b| self.binding_wants(view, b))
                .fold(Wants::default(), Wants::and),
            Binding::Macro(_) => Wants::ALL,
            Binding::Typable(_) | Binding::Menu(_) => Wants::default(),
        }
    }

    /// Whether the engine has a meaning for `key` now: bound where the
    /// view's pending keys stand, or awaited by a command or a prompt. An
    /// app asks before it routes a chord to the engine.
    pub fn takes(&self, view: &HelixView, key: Key) -> bool {
        // Escape always: it lets go of the keys pending.
        if view.wait.is_some() || view.prompt.is_some() || key.code == KeyCode::Esc {
            return true;
        }
        if !view.path.is_empty() {
            // A key no menu has ends the menu: the engine's to drop.
            return true;
        }
        self.keymaps.lookup(view.mode, &[key]).is_some()
    }

    /// Whether keys are pending and the menu they opened binds `key`
    /// (`C-w C-s`, Space `G` `C-c`): such a chord is the engine's whatever
    /// Ctrl chords the app leaves to its own keymap.
    pub fn binds_pending(&self, view: &HelixView, key: Key) -> bool {
        if view.path.is_empty() || view.wait.is_some() || view.prompt.is_some() {
            return false;
        }
        let mut path = view.path.clone();
        path.push(key);
        self.keymaps.lookup(view.mode, &path).is_some()
    }
}

// ---- positions through edits ------------------------------------------------------

/// The edits after `seen`, oldest first; none for a place of no version, or
/// when the log no longer goes back that far (the caller clamps).
fn edits_since(buffer: &Buffer, seen: Option<u64>) -> Vec<Edit> {
    seen.and_then(|v| buffer.edits_since(v)).unwrap_or_default()
}

fn moved(at: usize, edits: &[Edit]) -> usize {
    edits.iter().fold(at, |at, e| e.adjust(at))
}

/// [`moved`] for a selection's start: text put in right at it is before it,
/// as text put in right at its end is after it.
fn moved_start(at: usize, edits: &[Edit]) -> usize {
    edits.iter().fold(at, |at, e| {
        if at == e.offset && e.old_len == 0 {
            at + e.new_len
        } else {
            e.adjust(at)
        }
    })
}

fn move_ranges(ranges: &mut [Range], edits: &[Edit]) {
    if edits.is_empty() {
        return;
    }
    for r in ranges {
        let from = moved_start(r.from(), edits);
        let to = moved(r.to(), edits).max(from);
        *r = Range::new(from, to).directed(r.forward());
    }
}

// ---- running a key --------------------------------------------------------------

pub(crate) struct Exec<'a> {
    pub hx: &'a mut Helix,
    pub view: &'a mut HelixView,
    pub buf: &'a mut Buffer,
    pub cur: &'a mut Cursor,
    pub ctx: &'a Context<'a>,
    pub out: Vec<Effect>,
    /// The command under way keeps the count and register for what it
    /// waits for (`"`, a digit, a command that awaits a key).
    pub keep_pending: bool,
    /// The command running, which an insert it begins is repeated by.
    pub command: Option<usize>,
    /// `.` is doing the last insert again.
    pub repeating: bool,
    /// When the key came, how much text a replay made since, and whether
    /// the key was stopped for either.
    pub began: Instant,
    pub made: usize,
    pub stopped: bool,
}

impl<'a> Exec<'a> {
    fn new(
        hx: &'a mut Helix,
        view: &'a mut HelixView,
        buf: &'a mut Buffer,
        cur: &'a mut Cursor,
        ctx: &'a Context<'a>,
    ) -> Exec<'a> {
        Exec {
            hx,
            view,
            buf,
            cur,
            ctx,
            out: Vec::new(),
            keep_pending: false,
            command: None,
            repeating: false,
            began: Instant::now(),
            made: 0,
            stopped: false,
        }
    }
}

impl Exec<'_> {
    /// After a key: the cursor shows the selections, and every position
    /// kept is of the buffer as it is now.
    fn finish(&mut self) {
        self.render();
        self.follow_places();
        let now = self.buf.version();
        if self.view.seen != Some(now) {
            self.view.expanded.clear();
        }
        self.view.seen = Some(now);
    }

    /// Whether the key has used up its time ([`KEY_TIME`]), said once.
    pub fn out_of_time(&mut self) -> bool {
        if !self.stopped && self.began.elapsed() > KEY_TIME {
            self.stopped = true;
            self.err(format!("Stopped after {} s", KEY_TIME.as_secs()));
        }
        self.stopped
    }

    /// Whether `made` bytes of new text are few enough for one key to make
    /// ([`MAX_MADE`]); said when not. `repeated`: the text is made of copies
    /// (a count, one value at several selections); text that is there once
    /// already may be as long as it is.
    pub fn fits(&mut self, made: usize, repeated: bool) -> bool {
        if !repeated || made <= MAX_MADE {
            return true;
        }
        self.err(format!(
            "Not done: it would make {} MB of text, and one key makes {} MB at most",
            made.div_ceil(1024 * 1024),
            MAX_MADE / (1024 * 1024)
        ));
        false
    }

    /// Whether a replay may put `more` bytes in: a macro may double the text
    /// with each round, so all it makes counts, and the first refusal stops it.
    pub fn replay_fits(&mut self, more: usize) -> bool {
        if self.hx.replaying == 0 {
            return true;
        }
        self.made = self.made.saturating_add(more);
        if self.stopped || !self.fits(self.made, true) {
            self.stopped = true;
        }
        !self.stopped
    }

    /// The jumplist and the last modification through what was edited since
    /// they were last looked at, the engine's own edits too.
    pub(crate) fn follow_places(&mut self) {
        let now = self.buf.version();
        if self.view.places_seen == Some(now) {
            return;
        }
        let edits = edits_since(self.buf, self.view.places_seen);
        for (_, ranges, _) in &mut self.view.jumps {
            move_ranges(ranges, &edits);
        }
        if let Some(at) = &mut self.view.last_modification {
            *at = moved(*at, &edits);
        }
        self.view.places_seen = Some(now);
    }

    /// Where the text was just changed (`g.`): the end of what was put in
    /// for the primary selection.
    pub(crate) fn modified_at(&mut self, at: usize) {
        self.follow_places();
        self.view.last_modification = Some(at);
    }

    pub fn len(&self) -> usize {
        self.buf.len_chars()
    }

    pub fn count(&self) -> usize {
        self.view.count.unwrap_or(1).max(1)
    }

    pub fn extend(&self) -> bool {
        self.view.mode == Mode::Select
    }

    pub fn msg(&mut self, text: impl Into<String>) {
        self.out.push(Effect::Message(text.into()));
    }

    pub fn err(&mut self, text: impl Into<String>) {
        self.out.push(Effect::Error(text.into()));
    }

    pub fn primary(&self) -> Range {
        self.view.sel[self.view.primary.min(self.view.sel.len() - 1)]
    }

    /// Replaces the selections (sorted, overlapping ones joined, each at
    /// least a char wide where the text has one).
    pub fn set_sel(&mut self, ranges: Vec<Range>, primary: usize) {
        let len = self.len();
        let ranges: Vec<Range> = ranges
            .into_iter()
            .map(|r| r.clamped(len).widened(self.buf))
            .collect();
        let (sel, primary) = normalize(ranges, primary);
        self.view.sel = sel;
        self.view.primary = primary;
    }

    /// Every selection through `f`.
    pub fn map_sel(&mut self, f: impl Fn(&Buffer, Range) -> Range) {
        let ranges: Vec<Range> = self.view.sel.iter().map(|r| f(self.buf, *r)).collect();
        let primary = self.view.primary;
        self.set_sel(ranges, primary);
    }

    /// Replacements (char ranges of the text as it is, apart) as one undo
    /// step. The edits sorted, each with its new text's length: what
    /// [`text::mapped`] moves positions through.
    pub fn edit(&mut self, mut edits: Vec<(Span<usize>, String)>) -> Vec<(Span<usize>, usize)> {
        edits.retain(|(r, t)| !(r.is_empty() && t.is_empty()));
        edits.sort_by_key(|(r, _)| (r.start, r.end));
        let lens: Vec<(Span<usize>, usize)> = edits
            .iter()
            .map(|(r, t)| (r.clone(), t.chars().count()))
            .collect();
        if edits.is_empty() {
            return lens;
        }
        if !self.replay_fits(edits.iter().map(|(_, t)| t.len()).sum()) {
            return Vec::new();
        }
        self.follow_places();
        // The primary selection's own edit.
        let from = self.primary().from();
        let own = match self.view.sel.len() == lens.len() {
            true => lens.get(self.view.primary),
            false => lens.iter().find(|(r, _)| r.end >= from),
        };
        let own = own.or(lens.last()).cloned();
        // The cursor shows the selections as they were, for undo to restore.
        self.render();
        self.cur.replace_ranges_in_place(self.buf, edits);
        if let Some((own, new)) = own {
            self.modified_at(text::mapped(own.start, &lens, false) + new);
        }
        self.view.rendered = Some(self.cur.clone());
        lens
    }

    /// Before a key: what was edited since the last one (a save's trim, a
    /// reload, another view) moves every position the view keeps, and
    /// selections the app made itself become the view's.
    pub fn observe(&mut self) {
        self.follow_places();
        let len = self.len();
        let edits = edits_since(self.buf, self.view.seen);
        if self.view.seen != Some(self.buf.version()) {
            self.view.expanded.clear();
        }
        if let Some(p) = &mut self.view.prompt {
            move_ranges(&mut p.origin.0, &edits);
            for r in &mut p.origin.0 {
                *r = r.clamped(len);
            }
        }
        if !edits.is_empty() {
            for (word, _) in &mut self.view.labels {
                *word = moved_start(word.start, &edits)..moved(word.end, &edits);
            }
        }
        // A label's word that went, went with its label.
        self.view
            .labels
            .retain(|(w, _)| w.start < w.end && w.end <= len);
        if self.view.mode == Mode::Insert {
            self.track_insert();
            let mut ranges = self.view.sel.clone();
            move_ranges(&mut ranges, &edits);
            let primary = self.view.primary;
            self.set_sel(ranges, primary);
        } else {
            let still = !edits.is_empty() || self.view.pinned;
            let (sel, primary) = self.view.now(self.buf, self.cur);
            // The column `j` aims for lasts while nothing moved.
            if still || sel != self.view.sel {
                self.view.sel = sel;
            }
            self.view.primary = primary;
        }
        self.view.pinned = false;
        self.view.seen = Some(self.buf.version());
    }

    /// The cursor's selections as the view's: a caret is a selection one
    /// char wide, a selection keeps its direction.
    pub fn adopt(&mut self) {
        let primary = self.cur.primary_order();
        let ranges: Vec<Range> = self
            .cur
            .selections()
            .iter()
            .map(|s| Range::new(s.anchor, s.head))
            .collect();
        self.set_sel(ranges, primary);
    }

    /// Writes the selections to the cursor (not in insert mode, whose
    /// carets are the cursor's own).
    pub fn render(&mut self) {
        if self.view.mode == Mode::Insert {
            self.view.rendered = None;
            return;
        }
        let len = self.len();
        let sels: Vec<Selection> = self
            .view
            .sel
            .iter()
            .map(|r| Selection {
                anchor: r.anchor.min(len),
                head: r.head.min(len),
            })
            .collect();
        self.cur.set_selections(self.buf, sels, self.view.primary);
        self.view.rendered = Some(self.cur.clone());
    }

    // ---- registers --------------------------------------------------------

    /// What register `name` holds: a value per selection.
    pub fn read_register(&mut self, name: char) -> Vec<String> {
        match name {
            '_' => Vec::new(),
            '#' => (1..=self.live_ranges().len())
                .map(|i| i.to_string())
                .collect(),
            '.' => {
                let ranges = self.live_ranges();
                ranges.iter().map(|r| r.text(self.buf)).collect()
            }
            '%' => vec![self.ctx.file.unwrap_or("[scratch]").to_string()],
            '+' | '*' => {
                let text = self.ctx.clipboard.and_then(|read| read());
                match text {
                    Some(text) if text == self.hx.clipboard_values.join("\n") => {
                        self.hx.clipboard_values.clone()
                    }
                    Some(text) => vec![text],
                    None => self.hx.clipboard_values.clone(),
                }
            }
            _ => self.hx.registers.get(&name).cloned().unwrap_or_default(),
        }
    }

    pub fn write_register(&mut self, name: char, values: Vec<String>) {
        match name {
            '_' => {}
            '#' | '.' | '%' => self.err(format!("Register {name} is read-only")),
            '+' | '*' => {
                self.out.push(Effect::ClipboardWrite(values.join("\n")));
                self.hx.clipboard_values = values;
            }
            _ => {
                self.hx.registers.insert(name, values);
            }
        }
    }

    // ---- keys ---------------------------------------------------------------

    fn key(&mut self, key: Key) -> bool {
        // A macro records every key but the `Q` that ends it.
        if self.hx.replaying == 0 {
            if let Some((_, keys)) = &mut self.hx.recording {
                keys.push(key);
            }
        }
        if self.view.prompt.is_some() {
            self.prompt_key(key);
            return true;
        }
        if let Some(wait) = self.view.wait.take() {
            self.view.typed.push(key);
            if key.code == KeyCode::Esc {
                self.reset_pending();
                return true;
            }
            self.keep_pending = false;
            self.awaited(wait, key);
            if self.view.wait.is_none() && !self.keep_pending {
                self.reset_pending();
            }
            return true;
        }
        match self.view.mode {
            Mode::Insert => self.insert_key(key),
            _ => self.normal_key(key),
        }
    }

    pub fn reset_pending(&mut self) {
        self.view.typed.clear();
        self.view.path = self.view.sticky.clone();
        self.view.count = None;
        self.view.register = None;
        self.view.wait = None;
        self.view.labels.clear();
    }

    fn normal_key(&mut self, key: Key) -> bool {
        let plain = !key.ctrl && !key.alt;
        if key.code == KeyCode::Esc && plain {
            let in_menu = self.view.path.len() > self.view.sticky.len();
            let sticky = !self.view.sticky.is_empty();
            // A key of the config's own on Escape. A menu's keys let go of
            // are all Escape does inside one, whatever the menu or the mode
            // binds; a sticky menu ends and the key runs, a count stays its
            // (all as hx 25.07.1).
            let bound = self.hx.keymaps.lookup(self.view.mode, &[key]).cloned();
            let own = bound.filter(|b| match b {
                Binding::Command(ix) => !matches!(
                    crate::commands::COMMANDS[*ix].name,
                    "normal_mode" | "exit_select_mode"
                ),
                _ => true,
            });
            if let (Some(binding), false) = (own, in_menu) {
                self.view.sticky.clear();
                self.view.path.clear();
                self.press(key, binding);
                return true;
            }
            let pending =
                in_menu || sticky || self.view.count.is_some() || self.view.register.is_some();
            let several = self.view.sel.len() > 1;
            let select = self.view.mode == Mode::Select;
            self.view.sticky.clear();
            self.reset_pending();
            self.view.preview.clear();
            if select {
                self.view.mode = Mode::Normal;
            }
            // With nothing to end, Escape is the app's (a popup, a bar);
            // several selections stay, as Helix keeps them.
            return pending || several || select;
        }
        // A count: digits before a command, not inside a menu.
        if self.view.path.is_empty() && plain {
            if let KeyCode::Char(c @ '0'..='9') = key.code {
                if c != '0' || self.view.count.is_some() {
                    let n = self.view.count.unwrap_or(0);
                    self.view.count = Some(
                        n.saturating_mul(10)
                            .saturating_add(c as usize - '0' as usize)
                            .min(1_000_000),
                    );
                    return true;
                }
            }
        }
        let mut path = self.view.path.clone();
        path.push(key);
        match self.hx.keymaps.lookup(self.view.mode, &path).cloned() {
            Some(binding) => {
                self.press(key, binding);
                true
            }
            None => {
                let pending = !self.view.path.is_empty();
                if pending {
                    // A key no menu has: the menu closes (a sticky one stays).
                    self.reset_pending();
                    return true;
                }
                // An unbound chord is the app's; an unbound key types nothing.
                !(key.ctrl || key.alt)
            }
        }
    }

    /// The key at the end of the path pressed: its menu opened, or what it
    /// is bound to run.
    fn press(&mut self, key: Key, binding: Binding) {
        self.view.typed.push(key);
        if let Binding::Menu(menu) = &binding {
            self.view.path.push(key);
            if menu.sticky {
                self.view.sticky = self.view.path.clone();
            }
            return;
        }
        self.keep_pending = false;
        self.run(&binding);
        if self.view.wait.is_none() && !self.keep_pending {
            self.reset_pending();
        } else {
            self.view.path = self.view.sticky.clone();
        }
    }

    /// Runs what a key is bound to.
    pub fn run(&mut self, binding: &Binding) {
        match binding {
            Binding::Command(ix) => {
                let command = &crate::commands::COMMANDS[*ix];
                self.command = Some(*ix);
                (command.run)(self);
                // `]p` and its kin are what `Alt-.` repeats.
                if command.name.starts_with("goto_next_") || command.name.starts_with("goto_prev_")
                {
                    self.view.last_motion = Some(Motion::Command(*ix));
                }
            }
            Binding::Seq(list) => {
                for b in list {
                    self.run(b);
                }
            }
            Binding::Typable(line) => {
                let line = line.clone();
                self.command_line(&line);
            }
            Binding::Macro(keys) => {
                let keys = keys.clone();
                self.replay(&keys);
            }
            Binding::Menu(_) => {}
        }
    }

    /// Feeds keys as if typed (a macro, a `@keys` binding), nested a few
    /// deep at most.
    pub fn replay(&mut self, keys: &[Key]) {
        if self.hx.replaying >= 8 {
            self.err("Cannot replay from a macro that deep");
            return;
        }
        let inserting = self.view.mode == Mode::Insert;
        self.hx.replaying += 1;
        self.reset_pending();
        for &key in keys {
            if self.out_of_time() {
                break;
            }
            self.key(key);
        }
        self.hx.replaying -= 1;
        if self.stopped && !inserting && self.view.mode == Mode::Insert {
            // Not left in the middle of an insert nobody began.
            self.leave_insert();
        }
    }

    // ---- the jumplist ---------------------------------------------------------

    pub fn push_jump(&mut self) {
        self.follow_places();
        let file = self.ctx.file.unwrap_or("").to_string();
        let entry = (file, self.view.sel.clone(), self.view.primary);
        self.view.jumps.truncate(self.view.jump_at);
        if self.view.jumps.last() != Some(&entry) {
            self.view.jumps.push(entry);
        }
        if self.view.jumps.len() > 30 {
            self.view.jumps.remove(0);
        }
        self.view.jump_at = self.view.jumps.len();
    }

    /// The first row in view and the last, kept clear of `scrolloff`.
    pub fn view_rows(&self) -> (usize, usize) {
        let v = self.ctx.viewport;
        let last = text::end_row(self.buf);
        let top = v.top.min(last);
        let bottom = (v.top + v.rows.max(1) - 1).min(last);
        (top, bottom)
    }
}

/// A menu's popup.
impl Menu {
    pub fn info(&self) -> Info {
        let mut rows: Vec<(String, String)> = Vec::new();
        for (key, binding) in &self.keys {
            let what = binding.describe();
            let name = crate::keymap::key_name(key);
            // Keys bound to the same thing share a row, as Helix lists them.
            if let Some(row) = rows.iter_mut().find(|(_, w)| *w == what) {
                row.0.push_str(", ");
                row.0.push_str(&name);
            } else {
                rows.push((name, what));
            }
        }
        Info {
            title: self.name.clone(),
            rows,
        }
    }
}
