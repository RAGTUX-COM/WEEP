//! The prompt (Helix's one line at the bottom): `:` and its typable
//! commands, the regex prompts (`/`, `?`, `s`, `S`, `K`, `Alt-K`), which
//! show their result while typed, and the shell prompts. The search itself
//! (`n`, `N`, `*`) is here too, on weep-text's regex.

use crate::engine::{Exec, Helix, Mode, ShellError};
use crate::text::{self, ch, line_start, Range};
use regex::Regex;
use std::ops::Range as Span;
use weep_text::search::{Query, SearchOptions};
use weep_vim::{CaretShape, Effect, Key, KeyCode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PromptKind {
    Command,
    Search { forward: bool },
    Select,
    Split,
    Keep,
    Remove,
    Pipe,
    PipeTo,
    InsertOutput,
    AppendOutput,
    KeepPipe,
}

impl PromptKind {
    /// The prompt's name as Helix writes it before the text.
    fn name(&self) -> &'static str {
        match self {
            PromptKind::Command => ":",
            PromptKind::Search { forward: true } => "search:",
            PromptKind::Search { forward: false } => "rsearch:",
            PromptKind::Select => "select:",
            PromptKind::Split => "split:",
            PromptKind::Keep => "keep:",
            PromptKind::Remove => "remove:",
            PromptKind::Pipe => "pipe:",
            PromptKind::PipeTo => "pipe-to:",
            PromptKind::InsertOutput => "insert-output:",
            PromptKind::AppendOutput => "append-output:",
            PromptKind::KeepPipe => "keep-pipe:",
        }
    }

    pub fn prefix_char(&self) -> char {
        self.name().chars().next().unwrap_or(':')
    }

    pub fn label(&self) -> &'static str {
        &self.name()[1..]
    }

    /// The register its history is kept under.
    fn history(&self) -> char {
        match self {
            PromptKind::Command => ':',
            PromptKind::Search { .. }
            | PromptKind::Select
            | PromptKind::Split
            | PromptKind::Keep
            | PromptKind::Remove => '/',
            _ => '|',
        }
    }

    fn live(&self) -> bool {
        self.history() == '/'
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Prompt {
    pub kind: PromptKind,
    pub text: Vec<char>,
    pub caret: usize,
    history_at: Option<usize>,
    /// The selections when it opened: what a regex prompt works from, and
    /// what Escape puts back.
    /// Moved through what is edited outside the engine meanwhile
    /// (`Exec::observe`).
    pub origin: (Vec<Range>, usize),
    register: Option<char>,
    wait_register: bool,
    extend: bool,
    /// What Tab completes the text's last word to, the one Tab is on, and
    /// where in the text that word begins.
    pub items: Vec<Item>,
    pub picked: Option<usize>,
    stem: usize,
}

/// One completion of the prompt: what Tab puts in, and what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub text: String,
    pub shown: String,
    pub doc: String,
}

/// The options `:set`, `:get` and `:toggle` take.
pub const OPTION_KEYS: &[&str] = &[
    "auto-info",
    "scrolloff",
    "search.smart-case",
    "search.wrap-around",
    "text-width",
    "line-number",
    "cursor-shape.normal",
    "cursor-shape.insert",
    "cursor-shape.select",
    "jump-label-alphabet",
];

/// What a `:` line completes to: the place its last word begins and the
/// words it may become. A command's name first (those a name or alias of
/// which begins with what is typed, else those that hold it), then by the
/// command its argument: a path's entries from `entries`, a theme from
/// `themes`, an option's key.
pub fn complete(
    line: &str,
    entries: &dyn Fn(&str) -> Vec<(String, bool)>,
    themes: &dyn Fn() -> Vec<String>,
) -> (usize, Vec<(String, String)>) {
    let Some(space) = line.find(char::is_whitespace) else {
        let begins: Vec<(String, String)> = TYPABLE
            .iter()
            .filter(|(names, _)| names.iter().any(|n| n.starts_with(line)))
            .map(|(names, doc)| (names[0].to_string(), doc.to_string()))
            .collect();
        if !begins.is_empty() || line.is_empty() {
            return (0, begins);
        }
        let holds = TYPABLE
            .iter()
            .filter(|(names, _)| names[0].contains(line))
            .map(|(names, doc)| (names[0].to_string(), doc.to_string()))
            .collect();
        return (0, holds);
    };
    let name = &line[..space];
    let Some((names, _)) = TYPABLE.iter().find(|(names, _)| names.contains(&name)) else {
        return (line.chars().count(), Vec::new());
    };
    // The last word: what is after the last blank.
    let word_at = line
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    let word = &line[word_at..];
    let start = line[..word_at].chars().count();
    let first_arg = line[space..].trim_start().len() == word.len();
    let by_prefix = |all: Vec<String>| -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = all
            .iter()
            .filter(|t| t.starts_with(word))
            .map(|t| (t.clone(), String::new()))
            .collect();
        if out.is_empty() {
            out = all
                .iter()
                .filter(|t| t.contains(word))
                .map(|t| (t.clone(), String::new()))
                .collect();
        }
        out
    };
    let items = match names[0].trim_end_matches('!') {
        "open" | "vsplit" | "hsplit" | "write" | "write-quit" | "update" => {
            let (dir, stem) = match word.rfind('/') {
                Some(i) => (&word[..i + 1], &word[i + 1..]),
                None => ("", word),
            };
            let mut found: Vec<(String, bool)> = entries(dir)
                .into_iter()
                .filter(|(n, _)| {
                    n.starts_with(stem) && (stem.starts_with('.') || !n.starts_with('.'))
                })
                .collect();
            found.sort();
            found
                .into_iter()
                .map(|(n, folder)| {
                    (
                        format!("{dir}{n}{}", if folder { "/" } else { "" }),
                        String::new(),
                    )
                })
                .collect()
        }
        "theme" if first_arg => by_prefix(themes()),
        "set-option" | "get-option" | "toggle-option" if first_arg => {
            by_prefix(OPTION_KEYS.iter().map(|k| k.to_string()).collect())
        }
        _ => Vec::new(),
    };
    (start, items)
}

/// The typable commands, for the key hints and the docs: names (the first
/// the long one) and what each does.
pub const TYPABLE: &[(&[&str], &str)] = &[
    (&["write", "w"], "Write changes to disk"),
    (&["write!", "w!"], "Force write changes to disk"),
    (
        &["update", "u"],
        "Write changes only if the file has been modified",
    ),
    (&["quit", "q"], "Close the current view"),
    (&["quit!", "q!"], "Force close the current view"),
    (
        &["write-quit", "wq", "x"],
        "Write changes to disk and close the current view",
    ),
    (
        &["write-quit!", "wq!", "x!"],
        "Write changes to disk and close the current view forcefully",
    ),
    (
        &["write-all", "wa"],
        "Write changes from all buffers to disk",
    ),
    (
        &["write-quit-all", "wqa", "xa"],
        "Write changes from all buffers to disk and close all views",
    ),
    (&["quit-all", "qa"], "Close all views"),
    (&["quit-all!", "qa!"], "Force close all views"),
    (
        &["buffer-close", "bc", "bclose"],
        "Close the current buffer",
    ),
    (
        &["buffer-close!", "bc!", "bclose!"],
        "Close the current buffer forcefully",
    ),
    (
        &["buffer-close-others", "bco", "bcloseother"],
        "Close all buffers but the currently focused one",
    ),
    (&["buffer-next", "bn", "bnext"], "Goto next buffer"),
    (&["buffer-previous", "bp", "bprev"], "Goto previous buffer"),
    (
        &["open", "o", "edit", "e"],
        "Open a file from disk into the current view",
    ),
    (&["new", "n"], "Create a new scratch buffer"),
    (&["vsplit", "vs"], "Open the file in a vertical split"),
    (
        &["hsplit", "hs", "sp"],
        "Open the file in a horizontal split",
    ),
    (
        &["reload", "rl"],
        "Discard changes and reload from the source file",
    ),
    (&["format", "fmt"], "Format the file"),
    (
        &["lsp-restart"],
        "Restarts the language servers used by the current file",
    ),
    (&["theme"], "Change the editor theme"),
    (&["set-option", "set"], "Set a config option at runtime"),
    (
        &["get-option", "get"],
        "Get the current value of a config option",
    ),
    (
        &["toggle-option", "toggle"],
        "Toggle a config option at runtime",
    ),
    (&["sort"], "Sort ranges in selection"),
    (&["rsort"], "Sort ranges in selection in reverse order"),
    (
        &["reflow"],
        "Hard-wrap the current selection of lines to a given width",
    ),
    (&["goto", "g"], "Goto line number"),
    (&["pipe", "|"], "Pipe each selection to the shell command"),
    (
        &["pipe-to"],
        "Pipe each selection to the shell command, ignoring output",
    ),
    (&["run-shell-command", "sh", "!"], "Run a shell command"),
    (
        &["insert-output"],
        "Run shell command, inserting output before each selection",
    ),
    (
        &["append-output"],
        "Run shell command, appending output after each selection",
    ),
    (
        &["earlier", "ear"],
        "Jump back to an earlier point in edit history",
    ),
    (&["later", "lat"], "Jump to a later point in edit history"),
    (
        &["clipboard-yank"],
        "Yank main selection into system clipboard",
    ),
    (
        &["clipboard-paste-after"],
        "Paste system clipboard after selections",
    ),
    (
        &["clipboard-paste-before"],
        "Paste system clipboard before selections",
    ),
    (
        &["clipboard-paste-replace"],
        "Replace selections with content of system clipboard",
    ),
    (&["yank-join"], "Yank joined selections"),
    (&["clear-register"], "Clear given register, or all of them"),
    (&["indent-style"], "Set the indentation style for editing"),
    (
        &["character-info", "char"],
        "Get info about the character under the primary cursor",
    ),
    (&["config-open"], "Open the user config.toml file"),
    (&["config-reload"], "Refresh user config"),
    (&["echo"], "Prints the given arguments to the statusline"),
    (&["noop"], "Does nothing"),
];

impl Helix {
    /// Sets an editor option by Helix's key (`:set`, a config's
    /// `[editor]`): whether the engine has it (false: not an option the
    /// engine knows), or what is wrong with the value.
    pub fn set_option(&mut self, key: &str, value: &str) -> Result<bool, String> {
        let flag = || match value {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(format!("{key}: expected true or false, got {value}")),
        };
        let number = || {
            value
                .parse::<usize>()
                .map_err(|_| format!("{key}: expected a number, got {value}"))
        };
        let shape = || match value {
            "block" | "hidden" => Ok(CaretShape::Block),
            "bar" => Ok(CaretShape::Bar),
            "underline" => Ok(CaretShape::Underline),
            _ => Err(format!(
                "{key}: expected block, bar or underline, got {value}"
            )),
        };
        let o = &mut self.options;
        match key {
            "auto-info" => o.auto_info = flag()?,
            "scrolloff" => o.scrolloff = number()?,
            "search.smart-case" => o.smart_case = flag()?,
            "search.wrap-around" => o.wrap_around = flag()?,
            "text-width" => o.text_width = number()?.max(1),
            "line-number" => match value {
                "relative" => o.relative_number = true,
                "absolute" => o.relative_number = false,
                _ => return Err(format!("{key}: expected absolute or relative, got {value}")),
            },
            "cursor-shape.normal" => o.shape_normal = shape()?,
            "cursor-shape.insert" => o.shape_insert = shape()?,
            "cursor-shape.select" => o.shape_select = shape()?,
            "jump-label-alphabet" => {
                let mut chars: Vec<char> = Vec::new();
                for c in value.chars().filter(|c| !c.is_whitespace() && *c != '"') {
                    if !chars.contains(&c) {
                        chars.push(c);
                    }
                }
                if chars.is_empty() {
                    return Err(format!("{key}: expected the labels' chars"));
                }
                o.jump_alphabet = chars.into_iter().collect();
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// An option's value as `:get` says it; None for one the engine has not.
    pub fn option(&self, key: &str) -> Option<String> {
        let shape = |s: CaretShape| match s {
            CaretShape::Block => "block",
            CaretShape::Bar => "bar",
            CaretShape::Underline => "underline",
        };
        let o = &self.options;
        Some(match key {
            "auto-info" => o.auto_info.to_string(),
            "scrolloff" => o.scrolloff.to_string(),
            "search.smart-case" => o.smart_case.to_string(),
            "search.wrap-around" => o.wrap_around.to_string(),
            "text-width" => o.text_width.to_string(),
            "line-number" => if o.relative_number {
                "relative"
            } else {
                "absolute"
            }
            .to_string(),
            "cursor-shape.normal" => shape(o.shape_normal).to_string(),
            "cursor-shape.insert" => shape(o.shape_insert).to_string(),
            "cursor-shape.select" => shape(o.shape_select).to_string(),
            "jump-label-alphabet" => o.jump_alphabet.clone(),
            _ => return None,
        })
    }
}

impl Exec<'_> {
    pub(crate) fn open_prompt(&mut self, kind: PromptKind) {
        self.view.prompt = Some(Prompt {
            kind,
            text: Vec::new(),
            caret: 0,
            history_at: None,
            origin: (self.view.sel.clone(), self.view.primary),
            register: self.view.register,
            wait_register: false,
            extend: self.view.mode == Mode::Select,
            items: Vec::new(),
            picked: None,
            stem: 0,
        });
        self.prompt_complete();
    }

    /// The completions of the `:` line as it stands, none picked.
    fn prompt_complete(&mut self) {
        let Some(p) = &mut self.view.prompt else {
            return;
        };
        p.items.clear();
        p.picked = None;
        if p.kind != PromptKind::Command || p.caret != p.text.len() {
            return;
        }
        let line: String = p.text.iter().collect();
        let source = self.ctx.complete;
        let entries = |dir: &str| source.map(|s| s.entries(dir)).unwrap_or_default();
        let themes = || source.map(|s| s.themes()).unwrap_or_default();
        let (stem, items) = complete(&line, &entries, &themes);
        p.stem = stem;
        p.items = items
            .into_iter()
            .map(|(text, doc)| Item {
                shown: text.clone(),
                text,
                doc,
            })
            .collect();
    }

    /// Tab and Shift+Tab: the next or previous completion put in the line.
    fn prompt_tab(&mut self, back: bool) {
        let Some(p) = &mut self.view.prompt else {
            return;
        };
        let n = p.items.len();
        if n == 0 {
            return;
        }
        let at = match (p.picked, back) {
            (None, false) => 0,
            (None, true) => n - 1,
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
        };
        p.picked = Some(at);
        let stem = p.stem.min(p.text.len());
        p.text.truncate(stem);
        p.text.extend(p.items[at].text.chars());
        p.caret = p.text.len();
        // The one completion there is: the next Tab completes what follows
        // it (a folder's entries).
        if n == 1 {
            self.prompt_complete();
        }
    }

    pub(crate) fn prompt_key(&mut self, key: Key) {
        let Some(mut p) = self.view.prompt.take() else {
            return;
        };
        if p.wait_register {
            p.wait_register = false;
            if let Some(c) = key.plain() {
                let text = self.read_register(c).join("\n");
                for c in text.chars().filter(|c| *c != '\n') {
                    p.text.insert(p.caret, c);
                    p.caret += 1;
                }
            }
            self.view.prompt = Some(p);
            self.prompt_complete();
            return self.prompt_changed();
        }
        let word_left = |p: &Prompt| {
            let mut i = p.caret;
            while i > 0 && p.text[i - 1].is_whitespace() {
                i -= 1;
            }
            while i > 0 && !p.text[i - 1].is_whitespace() {
                i -= 1;
            }
            i
        };
        let word_right = |p: &Prompt| {
            let mut i = p.caret;
            while i < p.text.len() && p.text[i].is_whitespace() {
                i += 1;
            }
            while i < p.text.len() && !p.text[i].is_whitespace() {
                i += 1;
            }
            i
        };
        if key.code == KeyCode::Tab && !key.ctrl && !key.alt {
            self.view.prompt = Some(p);
            return self.prompt_tab(key.shift);
        }
        let before = (p.text.clone(), p.caret);
        let ctrl = |c: char| key.is_ctrl(c);
        let alt = |c: char| key.alt && !key.ctrl && key.code == KeyCode::Char(c);
        match key.code {
            KeyCode::Esc => return self.prompt_cancel(p),
            _ if ctrl('c') => return self.prompt_cancel(p),
            KeyCode::Enter => return self.prompt_accept(p),
            _ if ctrl('m') || ctrl('j') => return self.prompt_accept(p),
            KeyCode::Left if key.ctrl => p.caret = word_left(&p),
            KeyCode::Right if key.ctrl => p.caret = word_right(&p),
            _ if alt('b') => p.caret = word_left(&p),
            _ if alt('f') => p.caret = word_right(&p),
            KeyCode::Left => p.caret = p.caret.saturating_sub(1),
            KeyCode::Right => p.caret = (p.caret + 1).min(p.text.len()),
            _ if ctrl('b') => p.caret = p.caret.saturating_sub(1),
            _ if ctrl('f') => p.caret = (p.caret + 1).min(p.text.len()),
            KeyCode::Home => p.caret = 0,
            KeyCode::End => p.caret = p.text.len(),
            _ if ctrl('a') => p.caret = 0,
            _ if ctrl('e') => p.caret = p.text.len(),
            KeyCode::Backspace if key.alt || key.ctrl => {
                let to = word_left(&p);
                p.text.drain(to..p.caret);
                p.caret = to;
            }
            _ if ctrl('w') => {
                let to = word_left(&p);
                p.text.drain(to..p.caret);
                p.caret = to;
            }
            KeyCode::Delete if key.alt || key.ctrl => {
                let to = word_right(&p);
                p.text.drain(p.caret..to);
            }
            _ if alt('d') => {
                let to = word_right(&p);
                p.text.drain(p.caret..to);
            }
            _ if ctrl('u') => {
                p.text.drain(..p.caret);
                p.caret = 0;
            }
            _ if ctrl('k') => p.text.truncate(p.caret),
            KeyCode::Backspace => {
                if p.text.is_empty() {
                    // Nothing left to delete: the prompt closes.
                    return self.prompt_cancel(p);
                }
                if p.caret > 0 {
                    p.caret -= 1;
                    p.text.remove(p.caret);
                }
            }
            _ if ctrl('h') => {
                if p.caret > 0 {
                    p.caret -= 1;
                    p.text.remove(p.caret);
                }
            }
            KeyCode::Delete => {
                if p.caret < p.text.len() {
                    p.text.remove(p.caret);
                }
            }
            _ if ctrl('d') => {
                if p.caret < p.text.len() {
                    p.text.remove(p.caret);
                }
            }
            _ if ctrl('r') => p.wait_register = true,
            _ if ctrl('s') => {
                // The word under the document's cursor.
                let at = p.origin.0[p.origin.1.min(p.origin.0.len() - 1)].cursor(self.buf);
                if let Some(span) = weep_vim::object::object(self.buf, at, 'w', true, 1) {
                    for c in self.buf.slice(span.range).chars() {
                        p.text.insert(p.caret, c);
                        p.caret += 1;
                    }
                }
            }
            KeyCode::Up | KeyCode::Down => self.prompt_history(&mut p, key.code == KeyCode::Up),
            _ if ctrl('p') => self.prompt_history(&mut p, true),
            _ if ctrl('n') => self.prompt_history(&mut p, false),
            KeyCode::Char(c) if !key.ctrl && !key.alt => {
                p.text.insert(p.caret, c);
                p.caret += 1;
            }
            _ => {}
        }
        let changed = p.text != before.0;
        let moved = p.caret != before.1;
        self.view.prompt = Some(p);
        if changed || moved {
            self.prompt_complete();
        }
        if changed {
            self.prompt_changed();
        }
    }

    fn prompt_history(&mut self, p: &mut Prompt, older: bool) {
        let list = self
            .hx
            .history
            .get(&p.kind.history())
            .cloned()
            .unwrap_or_default();
        if list.is_empty() {
            return;
        }
        let at = match (p.history_at, older) {
            (None, true) => list.len() - 1,
            (Some(i), true) => i.saturating_sub(1),
            (Some(i), false) if i + 1 < list.len() => i + 1,
            _ => return,
        };
        p.history_at = Some(at);
        p.text = list[at].chars().collect();
        p.caret = p.text.len();
    }

    fn prompt_cancel(&mut self, p: Prompt) {
        if p.kind.live() {
            self.set_sel(p.origin.0, p.origin.1);
        }
        self.reset_pending();
    }

    /// A regex prompt shows what it would do as it is typed.
    fn prompt_changed(&mut self) {
        let Some(p) = self.view.prompt.clone() else {
            return;
        };
        if !p.kind.live() {
            return;
        }
        let text: String = p.text.iter().collect();
        self.set_sel(p.origin.0.clone(), p.origin.1);
        if text.is_empty() {
            return;
        }
        if let Ok(re) = self.regex(&text) {
            let mut said = Vec::new();
            std::mem::swap(&mut said, &mut self.out);
            self.apply_regex(&p, &re);
            // A preview says nothing.
            self.out = said;
        }
    }

    fn prompt_accept(&mut self, p: Prompt) {
        let mut text: String = p.text.iter().collect();
        let history = p.kind.history();
        if text.is_empty() && p.kind.live() {
            // An empty regex prompt takes the last one.
            let last = if matches!(p.kind, PromptKind::Search { .. }) {
                self.read_register(p.register.unwrap_or('/'))
                    .into_iter()
                    .next()
            } else {
                self.hx
                    .history
                    .get(&history)
                    .and_then(|h| h.last().cloned())
            };
            text = last.unwrap_or_default();
        }
        let saved = (self.view.count, self.view.register);
        self.reset_pending();
        if text.is_empty() {
            if p.kind.live() {
                self.set_sel(p.origin.0, p.origin.1);
            }
            return;
        }
        let list = self.hx.history.entry(history).or_default();
        list.retain(|h| *h != text);
        list.push(text.clone());
        if list.len() > 100 {
            list.remove(0);
        }
        (self.view.count, self.view.register) = saved;
        match p.kind {
            PromptKind::Command => self.command_line(&text),
            PromptKind::Pipe
            | PromptKind::PipeTo
            | PromptKind::InsertOutput
            | PromptKind::AppendOutput
            | PromptKind::KeepPipe => self.shell(p.kind, &text),
            _ => {
                self.set_sel(p.origin.0.clone(), p.origin.1);
                match self.regex(&text) {
                    Ok(re) => {
                        if matches!(p.kind, PromptKind::Search { .. }) {
                            self.push_jump();
                            self.write_register(p.register.unwrap_or('/'), vec![text]);
                        }
                        self.apply_regex(&p, &re);
                    }
                    Err(e) => self.err(format!("Invalid regex: {e}")),
                }
            }
        }
        self.view.count = None;
        self.view.register = None;
    }

    fn apply_regex(&mut self, p: &Prompt, re: &Regex) {
        match p.kind {
            PromptKind::Search { forward } => self.search_with(re, forward, p.extend),
            PromptKind::Select => {
                let mut ranges = Vec::new();
                for r in &p.origin.0 {
                    let text = r.text(self.buf);
                    for m in char_matches(&text, re) {
                        // An empty match (`$`) is a cursor there, but at the
                        // selection's end, where it is past what is searched.
                        if !m.is_empty() || m.start < r.len() {
                            ranges.push(Range::new(r.from() + m.start, r.from() + m.end));
                        }
                    }
                }
                if ranges.is_empty() {
                    self.err("nothing selected");
                } else {
                    self.set_sel(ranges, 0);
                }
            }
            PromptKind::Split => {
                let mut ranges = Vec::new();
                for r in &p.origin.0 {
                    let text = r.text(self.buf);
                    let mut start = r.from();
                    for m in char_matches(&text, re) {
                        if m.is_empty() {
                            continue;
                        }
                        // A piece may be empty (a match at the start, two
                        // matches in a row): a cursor there, as Helix keeps it.
                        ranges.push(Range::new(start, r.from() + m.start));
                        start = r.from() + m.end;
                    }
                    if start < r.to() {
                        ranges.push(Range::new(start, r.to()));
                    }
                }
                if !ranges.is_empty() {
                    self.set_sel(ranges, 0);
                }
            }
            PromptKind::Keep | PromptKind::Remove => {
                let keep = p.kind == PromptKind::Keep;
                let mut ranges = Vec::new();
                let mut primary = 0;
                for (i, r) in p.origin.0.iter().enumerate() {
                    if re.is_match(&r.text(self.buf)) == keep {
                        if i <= p.origin.1 {
                            primary = ranges.len();
                        }
                        ranges.push(*r);
                    }
                }
                if ranges.is_empty() {
                    self.err("no selections remaining");
                } else {
                    self.set_sel(ranges, primary);
                }
            }
            _ => {}
        }
    }

    /// A pattern as a regex: Rust's syntax, as Helix's; with
    /// `search.smart-case` without regard to case unless it has a capital.
    pub(crate) fn regex(&self, pattern: &str) -> Result<Regex, String> {
        let sensitive = !self.hx.options.smart_case || pattern.chars().any(char::is_uppercase);
        Query::new(
            pattern,
            SearchOptions {
                case_sensitive: sensitive,
                regex: true,
                ..Default::default()
            },
        )
        .map(|q| q.regex().clone())
    }

    /// The match after the primary selection (before it, backward), round
    /// the text's end with `search.wrap-around`: it becomes the primary
    /// selection, or with `extend` one more.
    pub(crate) fn search_with(&mut self, re: &Regex, forward: bool, extend: bool) {
        self.search_steps(re, forward, extend, 1);
    }

    /// `n` such steps, over the matches found once.
    fn search_steps(&mut self, re: &Regex, forward: bool, extend: bool, n: usize) {
        let all: Vec<Span<usize>> = char_matches(&self.buf.text(), re)
            .into_iter()
            .filter(|m| !m.is_empty())
            .collect();
        let count = all.len();
        // Round the text more than twice is where one round less ends.
        let n = if n > 2 * count {
            count + n % count.max(1)
        } else {
            n
        };
        let wrap = self.hx.options.wrap_around;
        let direction = self.primary().forward();
        // What the primary selection covers: the match last gone to, with
        // the selections it ran into.
        let mut here = self.primary();
        let mut wrapped = false;
        let mut missed = false;
        let mut added: Vec<Range> = Vec::new();
        for _ in 0..n.max(1) {
            let found = if forward {
                all.get(all.partition_point(|m| m.start < here.to()))
            } else {
                let before = all.partition_point(|m| m.end <= here.from());
                before.checked_sub(1).and_then(|i| all.get(i))
            };
            let found = match found {
                None if wrap => {
                    let m = if forward { all.first() } else { all.last() };
                    wrapped |= m.is_some();
                    m
                }
                found => found,
            };
            let Some(m) = found else {
                missed = true;
                break;
            };
            let range = Range::new(m.start, m.end).directed(direction);
            if extend {
                added.push(range);
                here = with_overlapping(range, &self.view.sel);
            } else {
                let mut ranges = self.view.sel.clone();
                let at = self.view.primary;
                ranges[at] = range;
                self.set_sel(ranges, at);
                here = self.primary();
            }
            if self.out_of_time() {
                break;
            }
        }
        if !added.is_empty() {
            let mut ranges = self.view.sel.clone();
            ranges.extend(added);
            let last = ranges.len() - 1;
            self.set_sel(ranges, last);
        }
        if wrapped {
            self.msg("Wrapped around document");
        }
        if missed {
            self.err("No more matches");
        }
        if !missed || n > 1 {
            self.out
                .push(Effect::ScrollCaret(weep_vim::ScrollTo::Center));
        }
    }

    fn search_register(&mut self, forward: bool, extend: bool) {
        let reg = self.view.register.unwrap_or('/');
        let Some(pattern) = self.read_register(reg).into_iter().next() else {
            self.err("No search pattern");
            return;
        };
        let n = self.count();
        match self.regex(&pattern) {
            Ok(re) => {
                self.push_jump();
                self.search_steps(&re, forward, extend, n);
            }
            Err(e) => self.err(format!("Invalid regex: {e}")),
        }
    }
    pub(crate) fn search_next(&mut self) {
        self.search_register(true, false);
    }
    pub(crate) fn search_prev(&mut self) {
        self.search_register(false, false);
    }
    pub(crate) fn extend_search_next(&mut self) {
        self.search_register(true, true);
    }
    pub(crate) fn extend_search_prev(&mut self) {
        self.search_register(false, true);
    }

    fn selection_pattern(&mut self, boundaries: bool) {
        let reg = self.view.register.unwrap_or('/');
        let mut parts: Vec<String> = Vec::new();
        for r in &self.view.sel {
            let text = r.text(self.buf);
            if text.is_empty() {
                continue;
            }
            let mut part = regex::escape(&text);
            if boundaries {
                let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
                let first = word(text.chars().next());
                let last = word(text.chars().last());
                let before = word(r.from().checked_sub(1).and_then(|p| ch(self.buf, p)));
                let after = word(ch(self.buf, r.to()));
                if first && !before {
                    part = format!("\\b{part}");
                }
                if last && !after {
                    part = format!("{part}\\b");
                }
            }
            if !parts.contains(&part) {
                parts.push(part);
            }
        }
        if parts.is_empty() {
            return;
        }
        let pattern = parts.join("|");
        self.msg(format!("register '{reg}' set to '{pattern}'"));
        self.write_register(reg, vec![pattern]);
    }
    pub(crate) fn search_selection(&mut self) {
        self.selection_pattern(false);
    }
    pub(crate) fn search_selection_detect_word_boundaries(&mut self) {
        self.selection_pattern(true);
    }

    // ---- the shell ----------------------------------------------------------------

    fn shell(&mut self, kind: PromptKind, line: &str) {
        let Some(shell) = self.ctx.shell else {
            self.err("No shell to run a command with here");
            return;
        };
        let inputs: Vec<String> = self.view.sel.iter().map(|r| r.text(self.buf)).collect();
        let mut outputs: Vec<Result<String, ShellError>> = Vec::new();
        for input in &inputs {
            let out = shell(line, input).map(|mut out| {
                // A selection without a final line break takes none back.
                if !input.ends_with('\n') && out.ends_with('\n') {
                    out.pop();
                }
                out
            });
            match out {
                // The first failure ends it, nothing being changed; for `$` a
                // failure is an answer, but no time left is not.
                Err(e) if kind != PromptKind::KeepPipe || matches!(e, ShellError::OutOfTime(_)) => {
                    return self.err(e.message());
                }
                out => outputs.push(out),
            }
        }
        if kind == PromptKind::KeepPipe {
            let ranges: Vec<Range> = self
                .view
                .sel
                .iter()
                .zip(&outputs)
                .filter(|(_, o)| o.is_ok())
                .map(|(r, _)| *r)
                .collect();
            if ranges.is_empty() {
                self.err("No selections remaining");
            } else {
                self.set_sel(ranges, 0);
            }
            return;
        }
        let outputs: Vec<String> = outputs.into_iter().flatten().collect();
        match kind {
            PromptKind::PipeTo => {}
            PromptKind::Pipe => self.replace_with_texts(outputs),
            _ => {
                let after = kind == PromptKind::AppendOutput;
                let edits = self
                    .view
                    .sel
                    .iter()
                    .zip(outputs)
                    .map(|(r, out)| {
                        let at = if after { r.to() } else { r.from() };
                        (at..at, out)
                    })
                    .collect();
                let lens = self.edit(edits);
                let mut shift = 0;
                let mut ranges = Vec::new();
                for (range, len) in &lens {
                    ranges.push(Range::new(range.start + shift, range.start + shift + len));
                    shift += len;
                }
                if !ranges.is_empty() {
                    let p = self.view.primary.min(ranges.len() - 1);
                    self.set_sel(ranges, p);
                }
            }
        }
    }

    /// Each selection's text replaced by its own new text, which stays
    /// selected.
    fn replace_with_texts(&mut self, texts: Vec<String>) {
        let edits: Vec<(Span<usize>, String)> = self
            .view
            .sel
            .iter()
            .zip(texts)
            .map(|(r, t)| (r.from()..r.to(), t))
            .collect();
        let lens = self.edit(edits);
        let mut shift = 0isize;
        let mut ranges = Vec::new();
        for (range, len) in &lens {
            let from = (range.start as isize + shift) as usize;
            ranges.push(Range::new(from, from + len));
            shift += *len as isize - range.len() as isize;
        }
        if ranges.len() == self.view.sel.len() {
            let p = self.view.primary;
            self.set_sel(ranges, p);
        } else {
            self.adopt();
        }
    }

    // ---- the typable commands -------------------------------------------------------

    /// Runs a `:` line.
    pub(crate) fn command_line(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        if let Ok(n) = line.parse::<usize>() {
            return self.goto_row(n);
        }
        let (name, args) = match line.split_once(char::is_whitespace) {
            Some((n, a)) => (n, a.trim()),
            None => (line, ""),
        };
        let Some((names, _)) = TYPABLE.iter().find(|(names, _)| names.contains(&name)) else {
            self.err(format!("no such command: '{name}'"));
            return;
        };
        let path = (!args.is_empty()).then(|| args.to_string());
        let n: usize = args.parse().unwrap_or(1);
        match names[0] {
            "write" | "update" => self.out.push(Effect::Write { path, force: false }),
            "write!" => self.out.push(Effect::Write { path, force: true }),
            "quit" | "buffer-close" => self.out.push(Effect::Close { force: false }),
            "quit!" | "buffer-close!" => self.out.push(Effect::Close { force: true }),
            "write-quit" | "write-quit!" => self.out.push(Effect::WriteClose),
            "write-all" => self.out.push(Effect::WriteAll),
            "write-quit-all" => self.out.push(Effect::QuitAll {
                force: false,
                write: true,
            }),
            "quit-all" => self.out.push(Effect::QuitAll {
                force: false,
                write: false,
            }),
            "quit-all!" => self.out.push(Effect::QuitAll {
                force: true,
                write: false,
            }),
            "buffer-close-others" => self.out.push(Effect::CloseOthers),
            "buffer-next" => self.out.push(Effect::NextTab(1)),
            "buffer-previous" => self.out.push(Effect::NextTab(-1)),
            "open" => match path {
                Some(_) => self.out.push(Effect::Edit { path, force: false }),
                None => self.err("wrong argument count: open takes a path"),
            },
            "new" => self.out.push(Effect::NewTab(None)),
            "vsplit" | "hsplit" => {
                let vertical = names[0] == "vsplit";
                self.out.push(match path {
                    Some(_) => Effect::SplitAlone {
                        vertical,
                        open: Box::new(Effect::Edit { path, force: false }),
                    },
                    None => Effect::Split { vertical, path },
                });
            }
            "reload" => self.out.push(Effect::Edit {
                path: None,
                force: true,
            }),
            "format" => self.out.push(Effect::Action("reformat-code".into())),
            "lsp-restart" => self
                .out
                .push(Effect::Action("weep/smart/restart-servers".into())),
            "config-open" => self
                .out
                .push(Effect::Action("weep/helix/edit-config".into())),
            "config-reload" => self
                .out
                .push(Effect::Action("weep/helix/reload-config".into())),
            "theme" => match path {
                Some(value) => self.out.push(Effect::OptionSet {
                    name: "theme".into(),
                    value,
                }),
                None => self.out.push(Effect::Action("select-theme".into())),
            },
            "set-option" => match args.split_once(char::is_whitespace) {
                Some((key, value)) => self.set_option(key, value.trim()),
                None => self.err("usage: :set key value"),
            },
            "toggle-option" => {
                let key = args.split_whitespace().next().unwrap_or("");
                match self.hx.option(key).as_deref() {
                    Some("true") => self.set_option(key, "false"),
                    Some("false") => self.set_option(key, "true"),
                    Some("absolute") => self.set_option(key, "relative"),
                    Some("relative") => self.set_option(key, "absolute"),
                    _ => self.err(format!("Key `{key}` cannot be toggled")),
                }
            }
            "get-option" => match self.hx.option(args) {
                Some(value) => self.msg(value),
                None => self.err(format!("Unknown key `{args}`")),
            },
            "sort" | "rsort" => self.sort(names[0] == "rsort" || args.contains("--reverse")),
            "reflow" => {
                let width = args.parse().unwrap_or(self.hx.options.text_width).max(1);
                let unit = self.buf.indent.width.max(1);
                self.replace_each_text(|t| reflow(t, width, unit));
            }
            "goto" => match args.parse::<usize>() {
                Ok(n) => self.goto_row(n),
                Err(_) => self.err("usage: :goto line"),
            },
            "pipe" => self.shell(PromptKind::Pipe, args),
            "pipe-to" => self.shell(PromptKind::PipeTo, args),
            "insert-output" => self.shell(PromptKind::InsertOutput, args),
            "append-output" => self.shell(PromptKind::AppendOutput, args),
            "run-shell-command" => match self.ctx.shell {
                Some(shell) => match shell(args, "") {
                    Ok(out) => self.msg(out.trim_end().to_string()),
                    Err(e) => self.err(e.message()),
                },
                None => self.err("No shell to run a command with here"),
            },
            "earlier" | "later" => {
                self.view.count = Some(n);
                self.run(&crate::keymap::Binding::Command(
                    crate::keymap::command_index(if names[0] == "earlier" {
                        "undo"
                    } else {
                        "redo"
                    })
                    .expect("undo and redo are commands"),
                ));
            }
            "clipboard-yank" => self.by_name("yank_main_selection_to_clipboard"),
            "clipboard-paste-after" => self.by_name("paste_clipboard_after"),
            "clipboard-paste-before" => self.by_name("paste_clipboard_before"),
            "clipboard-paste-replace" => self.by_name("replace_selections_with_clipboard"),
            "yank-join" => self.by_name("yank_joined"),
            "clear-register" => match args.chars().next() {
                Some(c) => {
                    self.hx.registers.remove(&c);
                }
                None => self.hx.registers.clear(),
            },
            "indent-style" => {
                let indent = match args {
                    "" => {
                        let i = self.buf.indent;
                        let text = if i.use_tabs {
                            "tabs".to_string()
                        } else {
                            format!("{} spaces", i.width)
                        };
                        return self.msg(text);
                    }
                    "t" | "tabs" => weep_text::Indent::tabs(self.buf.indent.width),
                    other => match other.trim_end_matches("spaces").trim().parse::<usize>() {
                        Ok(n) if (1..=16).contains(&n) => weep_text::Indent::spaces(n),
                        _ => return self.err("invalid indent style"),
                    },
                };
                self.buf.set_indent(indent);
            }
            "character-info" => {
                if let Some(c) = ch(self.buf, self.primary().cursor(self.buf)) {
                    self.msg(format!(
                        "\"{}\" (U+{:04x}) Dec {}",
                        c.escape_debug(),
                        c as u32,
                        c as u32
                    ));
                }
            }
            "echo" => self.msg(args.to_string()),
            _ => {}
        }
    }

    fn by_name(&mut self, name: &str) {
        if let Some(ix) = crate::keymap::command_index(name) {
            self.run(&crate::keymap::Binding::Command(ix));
        }
    }

    fn goto_row(&mut self, n: usize) {
        self.push_jump();
        let row = n.max(1) - 1;
        let row = row.min(text::last_row(self.buf));
        let e = self.extend();
        self.map_sel(|b, r| r.put_cursor(b, line_start(b, row), e));
    }

    fn set_option(&mut self, key: &str, value: &str) {
        match self.hx.set_option(key, value) {
            Ok(true) => self.out.push(Effect::OptionSet {
                name: key.to_string(),
                value: value.to_string(),
            }),
            Ok(false) => self.err(format!(
                "Unknown key `{key}` (WEEP's Helix mode has no such option)"
            )),
            Err(e) => self.err(e),
        }
    }

    fn sort(&mut self, reverse: bool) {
        if self.view.sel.len() == 1 {
            self.err("Sorting requires multiple selections. Hint: split selection first");
            return;
        }
        let mut texts: Vec<String> = self.view.sel.iter().map(|r| r.text(self.buf)).collect();
        texts.sort();
        if reverse {
            texts.reverse();
        }
        self.replace_with_texts(texts);
    }

    fn replace_each_text(&mut self, f: impl Fn(&str) -> String) {
        let texts = self.view.sel.iter().map(|r| f(&r.text(self.buf))).collect();
        self.replace_with_texts(texts);
    }
}

/// `range` with those of `others` (in order and apart) it overlaps.
fn with_overlapping(range: Range, others: &[Range]) -> Range {
    let first = others.partition_point(|o| o.to() <= range.from());
    let (mut from, mut to) = (range.from(), range.to());
    for o in others[first..].iter().take_while(|o| o.from() < range.to()) {
        from = from.min(o.from());
        to = to.max(o.to());
    }
    Range::new(from, to).directed(range.forward())
}

/// A regex's matches in `text` as char ranges.
pub(crate) fn char_matches(text: &str, re: &Regex) -> Vec<Span<usize>> {
    let mut out = Vec::new();
    let mut chars = 0;
    let mut byte = 0;
    for m in re.find_iter(text) {
        chars += text[byte..m.start()].chars().count();
        let len = m.as_str().chars().count();
        out.push(chars..chars + len);
        chars += len;
        byte = m.end();
    }
    out
}

/// `:reflow`: each paragraph's words laid out again in lines of at most
/// `width` columns. The first line keeps its own indent and comment mark,
/// the lines after it take the second one's, as Helix has it (a paragraph
/// of one line: its own). A mark is one only where every line has it;
/// elsewhere it is a word like another, so no text is lost.
pub fn reflow(text: &str, width: usize, tab: usize) -> String {
    /// A line's blanks and marks before its text.
    fn lead(line: &str) -> &str {
        let mark = |c: char| c.is_whitespace() || matches!(c, '/' | '#' | '*' | '>' | '-' | ';');
        &line[..line.find(|c| !mark(c)).unwrap_or(line.len())]
    }
    fn blanks(line: &str) -> &str {
        &line[..line.len() - line.trim_start().len()]
    }
    let ends = text.ends_with('\n');
    let mut out: Vec<String> = Vec::new();
    let mut para: Vec<&str> = Vec::new();
    let flush = |para: &mut Vec<&str>, out: &mut Vec<String>| {
        let Some(first) = para.first().copied() else {
            return;
        };
        let mark = lead(first).trim();
        let marked = para.iter().all(|l| lead(l).trim() == mark);
        let prefix = if marked { lead } else { blanks };
        let rest = prefix(para.get(1).copied().unwrap_or(first));
        let cols = |s: &str| {
            s.chars()
                .map(|c| if c == '\t' { tab } else { 1 })
                .sum::<usize>()
        };
        let mut head = prefix(first);
        let mut line = String::new();
        // The columns of `line`, and the blanks between it and the next
        // word: kept, but where the line is broken. Only a space parts
        // words; a tab or a no-break space is in one.
        let mut used = 0;
        let mut gap = 0;
        for (i, l) in para.iter().enumerate() {
            gap += usize::from(i > 0);
            for word in l[prefix(l).len()..].split_inclusive(' ') {
                let text = word.strip_suffix(' ').unwrap_or(word);
                if !text.is_empty() {
                    let wide = cols(text);
                    if !line.is_empty() && cols(head) + used + gap + wide > width {
                        out.push(format!("{head}{line}"));
                        line.clear();
                        head = rest;
                        (used, gap) = (0, 0);
                    }
                    line.extend(std::iter::repeat_n(' ', gap));
                    line.push_str(text);
                    used += gap + wide;
                    gap = 0;
                }
                gap += word.len() - text.len();
            }
        }
        out.push(format!("{head}{line}").trim_end().to_string());
        para.clear();
    };
    for l in text.lines() {
        if l.trim().is_empty() {
            flush(&mut para, &mut out);
            out.push(String::new());
        } else {
            para.push(l);
        }
    }
    flush(&mut para, &mut out);
    let mut s = out.join("\n");
    if ends {
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflow_wraps_paragraphs_under_their_prefix() {
        assert_eq!(
            reflow("one two three four five\n", 10, 4),
            "one two\nthree four\nfive\n"
        );
        assert_eq!(
            reflow("// one two three\n// four\n\n  a b\n", 12, 4),
            "// one two\n// three\n// four\n\n  a b\n"
        );
    }

    #[test]
    fn matches_are_char_ranges() {
        let re = Regex::new("é+").unwrap();
        assert_eq!(char_matches("aéé b é", &re), vec![1..3, 6..7]);
    }
}
