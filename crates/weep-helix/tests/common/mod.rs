//! The tests' harness: a text with its selections marked (`^` at each
//! anchor, `|` at each head, `|*` at the primary's when there are several),
//! keys in Helix's macro notation, and the text with its selections after.

#![allow(dead_code)]

use weep_helix::*;
use weep_text::TextEditor;

pub struct Run {
    pub hx: Helix,
    pub view: HelixView,
    pub editor: TextEditor,
    pub effects: Vec<Effect>,
    pub consumed: bool,
    pub clipboard: Option<String>,
    pub indenter: bool,
    /// The runs of changed rows the context hands in.
    pub changes: Option<Vec<std::ops::Range<usize>>>,
}

/// The tests' folder and themes for the prompt's completions.
pub struct Files;

impl Completions for Files {
    fn entries(&self, dir: &str) -> Vec<(String, bool)> {
        let e = |n: &str, d: bool| (n.to_string(), d);
        match dir {
            "" => vec![
                e("src", true),
                e("Cargo.toml", false),
                e(".git", true),
                e("Cargo.lock", false),
            ],
            "src/" => vec![e("main.rs", false), e("lib", true)],
            "src/lib/" => vec![e("mod.rs", false)],
            _ => Vec::new(),
        }
    }
    fn themes(&self) -> Vec<String> {
        ["dark", "light", "dark_purple"].map(String::from).to_vec()
    }
}

/// A marked text as its text, ranges and primary. A text with no mark has
/// the cursor on its first char.
pub fn parse(marked: &str) -> (String, Vec<Range>, usize) {
    let mut text = String::new();
    let mut anchors: Vec<(usize, bool)> = Vec::new();
    let mut ranges = Vec::new();
    let mut primary = 0;
    let mut open: Option<(usize, bool)> = None;
    let chars: Vec<char> = marked.chars().collect();
    let mut i = 0;
    let mut at = 0;
    while i < chars.len() {
        match chars[i] {
            '^' | '|' => {
                let head = chars[i] == '|';
                let star = head && chars.get(i + 1) == Some(&'*');
                match open.take() {
                    Some((other, was_head)) if was_head != head => {
                        let (anchor, h) = if head { (other, at) } else { (at, other) };
                        if star || anchors.iter().any(|(_, s)| *s) {
                            primary = ranges.len();
                            anchors.clear();
                        }
                        ranges.push(Range::new(anchor, h));
                    }
                    _ => {
                        open = Some((at, head));
                        if star {
                            anchors.push((at, true));
                        }
                    }
                }
                if star {
                    i += 1;
                }
            }
            c => {
                text.push(c);
                at += 1;
            }
        }
        i += 1;
    }
    if ranges.is_empty() {
        ranges.push(Range::new(0, 1.min(text.chars().count())));
    }
    (text, ranges, primary)
}

pub fn marked(text: &str, ranges: &[Range], primary: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    for i in 0..=chars.len() {
        for (n, r) in ranges.iter().enumerate() {
            let star = if n == primary && ranges.len() > 1 {
                "*"
            } else {
                ""
            };
            if r.anchor == r.head && r.head == i {
                out.push_str(&format!("^|{star}"));
            } else if r.anchor == i {
                out.push('^');
            } else if r.head == i {
                out.push_str(&format!("|{star}"));
            }
        }
        if let Some(c) = chars.get(i) {
            out.push(*c);
        }
    }
    out
}

impl Run {
    pub fn new(text: &str) -> Run {
        let (text, ranges, primary) = parse(text);
        let mut view = HelixView::new();
        view.set_selections(ranges, primary);
        Run {
            hx: Helix::new(),
            view,
            editor: TextEditor::new(&text),
            effects: Vec::new(),
            consumed: false,
            clipboard: None,
            indenter: false,
            changes: None,
        }
    }

    pub fn keys_with(
        &mut self,
        keys: &str,
        syntax: Option<&dyn Syntax>,
        top: usize,
        rows: usize,
    ) -> &mut Run {
        let clip = self.clipboard.clone();
        let read = move || clip.clone();
        let shell = |line: &str, input: &str| run_shell(line, input).map_err(ShellError::Failed);
        let ctx = Context {
            file: Some("/w/main.rs"),
            viewport: Viewport { top, rows },
            clipboard: Some(&read),
            auto_pairs: false,
            indenter: self.indenter,
            shell: Some(&shell),
            syntax,
            changes: self.changes.as_deref(),
            visual: None,
            complete: Some(&Files),
        };
        self.effects.clear();
        for key in parse_keys(keys) {
            let o = self
                .hx
                .feed_editor(&mut self.view, &mut self.editor, &ctx, key);
            self.consumed = o.consumed;
            for e in &o.effects {
                if let Effect::ClipboardWrite(text) = e {
                    self.clipboard = Some(text.clone());
                }
            }
            self.effects.extend(o.effects);
        }
        self
    }

    pub fn keys(&mut self, keys: &str) -> &mut Run {
        self.keys_with(keys, None, 0, 40)
    }

    /// The text with its selections; in insert mode with `|` at each caret.
    pub fn shown(&self) -> String {
        if self.view.mode() == Mode::Insert {
            let text = self.editor.text();
            let carets: Vec<usize> = self.editor.selections().iter().map(|s| s.head).collect();
            let mut out = String::new();
            for (i, c) in text.chars().chain(std::iter::once('\0')).enumerate() {
                if carets.contains(&i) {
                    out.push('|');
                }
                if c != '\0' {
                    out.push(c);
                }
            }
            return out;
        }
        let (ranges, primary) = self.view.selections();
        marked(&self.editor.text(), ranges, primary)
    }

    pub fn text(&self) -> String {
        self.editor.text()
    }

    pub fn messages(&self) -> Vec<String> {
        self.effects
            .iter()
            .filter_map(|e| match e {
                Effect::Message(m) | Effect::Error(m) => Some(m.clone()),
                _ => None,
            })
            .collect()
    }
}

/// `text`, `keys`, the result: one row of a table.
pub fn check(rows: &[(&str, &str, &str)]) {
    let mut failed = Vec::new();
    for (text, keys, want) in rows {
        let mut run = Run::new(text);
        run.keys(keys);
        let got = run.shown();
        if got != *want {
            failed.push(format!(
                "{text:?} {keys:?}\n   want {want:?}\n    got {got:?}"
            ));
        }
    }
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));
}

/// A command line through `sh` with `input` on its standard input (the
/// tests' shell; unix only).
pub fn run_shell(line: &str, input: &str) -> Result<String, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("sh")
        .args(["-c", line])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("{line}: failed"))
    }
}
