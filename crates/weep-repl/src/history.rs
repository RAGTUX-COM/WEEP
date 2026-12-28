//! The entries typed into a console, oldest first, walked with Up and Down
//! as a shell's history is: Up from the field's text goes to the entry
//! before, Down back toward the text the walk started from, which comes
//! back as it was. An entry is the whole entry, several lines included.
//! The same entry twice in a row is kept once; the oldest go past
//! [`History::LIMIT`] (an estimate).
//!
//! Kept between runs of WEEP in a file per language and workspace
//! ([`file`], [`load`], [`append`]; 2026-12-24), bounded, for the user
//! alone; the caller keeps none where WEEP's own setting
//! `weep.console.keepHistory` is off. What a program was answered
//! (`input()`) is never an entry, and an entry any part of which was typed
//! while another ran is never remembered ([`Typed`]).

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    entries: Vec<String>,
    /// The entry shown while walking.
    at: Option<usize>,
    /// What was in the field when the walk started.
    draft: String,
}

impl History {
    /// How many entries a console keeps (estimate).
    pub const LIMIT: usize = 1000;

    /// From entries kept elsewhere, oldest first.
    pub fn from_entries(entries: Vec<String>) -> History {
        let mut h = History::default();
        for e in entries {
            h.push(&e);
        }
        h
    }

    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    /// Remembers an entry run (blank ones not) and ends the walk.
    pub fn push(&mut self, entry: &str) {
        let entry = entry.trim_end();
        self.reset();
        if entry.trim().is_empty() || self.entries.last().map(String::as_str) == Some(entry) {
            return;
        }
        self.entries.push(entry.to_string());
        if self.entries.len() > Self::LIMIT {
            let over = self.entries.len() - Self::LIMIT;
            self.entries.drain(..over);
        }
    }

    /// Up: the entry before the one shown, `current` kept as the draft when
    /// the walk starts. `None` at the oldest (the field stays).
    pub fn up(&mut self, current: &str) -> Option<String> {
        let next = match self.at {
            None => {
                if self.entries.is_empty() {
                    return None;
                }
                self.draft = current.to_string();
                self.entries.len() - 1
            }
            Some(0) => return None,
            Some(i) => i - 1,
        };
        self.at = Some(next);
        Some(self.entries[next].clone())
    }

    /// Down: the entry after the one shown, then the draft. `None` when not
    /// walking.
    pub fn down(&mut self) -> Option<String> {
        let i = self.at?;
        if i + 1 < self.entries.len() {
            self.at = Some(i + 1);
            Some(self.entries[i + 1].clone())
        } else {
            self.at = None;
            Some(std::mem::take(&mut self.draft))
        }
    }

    /// Whether Up or Down walked away from the draft.
    pub fn walking(&self) -> bool {
        self.at.is_some()
    }

    /// Ends the walk (an edit, a run).
    pub fn reset(&mut self) {
        self.at = None;
        self.draft.clear();
    }
}

// ---- what is not remembered -----------------------------------------------------

/// Whether what is being typed may be remembered. While an entry runs, a
/// line typed may be meant for a program it started that asks at a prompt
/// of its own (`getpass` in a child process, F#'s `Console.ReadLine`): the
/// console cannot tell a password from code, queues it, and later runs it
/// as an entry that fails. So the rule is by when, not by what: an entry
/// any part of which was typed or entered while another ran is in no
/// history, neither then nor when it runs, neither in memory (Up and Enter
/// would write it) nor on the disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Typed {
    while_running: bool,
}

impl Typed {
    /// The field's text changed by the user. `running`: an entry runs or
    /// asks; `empty`: nothing is left of what was typed (the field, the
    /// lines above it, the draft a walk keeps).
    pub fn changed(&mut self, running: bool, empty: bool) {
        self.while_running = !empty && (running || self.while_running);
    }

    /// Enter: `true` when the line entered, and all typed before it for the
    /// same entry, came while nothing ran.
    pub fn entered(&mut self, running: bool) -> bool {
        self.while_running |= running;
        !self.while_running
    }

    /// What was typed is gone (the entry was sent, or dropped).
    pub fn reset(&mut self) {
        self.while_running = false;
    }
}

// ---- kept between runs ---------------------------------------------------------

/// The longest entry kept in the file, in bytes (estimate): a file's worth
/// of code sent from the editor is the session's, not the history's.
pub const ENTRY_MAX: usize = 16 * 1024;

/// Where a console's history is kept between runs: WEEP's config folder
/// (its state: the query history `db-history/` and the snapshots lie there
/// too; a cache may be emptied, a history is the user's), a folder per
/// language's row, a file per workspace root:
/// `<config>/console-history/<language>/<folder>-<hash>.txt`. The root's
/// last folder is for whoever looks there, cut to [`NAME_MAX`] bytes; the
/// hash of the whole path (SHA-256's first 16 hex digits) tells two roots
/// apart, so `/w/a_b` and `/w/a b` keep theirs and no path is too long for
/// a file's name.
pub fn file(config_dir: &Path, language: &str, root: &Path) -> PathBuf {
    let flat = |text: &str| -> String {
        text.chars()
            .map(|c| match c {
                c if c.is_alphanumeric() || c == '.' || c == '-' => c,
                _ => '_',
            })
            .collect()
    };
    let mut name = flat(
        &root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    while name.len() > NAME_MAX {
        name.pop();
    }
    let hash: String = Sha256::digest(root.as_os_str().as_encoded_bytes())
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect();
    config_dir
        .join("console-history")
        .join(flat(language))
        .join(format!("{name}-{hash}.txt"))
}

/// The longest readable part of a history file's name, in bytes (estimate).
const NAME_MAX: usize = 64;

/// An entry as its line of the file: `\\` for a backslash, `\n` for a
/// line break, so an entry of several lines is one line.
fn escaped(entry: &str) -> String {
    let mut out = String::with_capacity(entry.len() + 8);
    for c in entry.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn unescaped(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// The history kept in `path`, oldest first: its last [`History::LIMIT`]
/// entries. A missing or unreadable file is an empty history. A file
/// grown past twice the limit is written again with what was read, so it
/// stays bounded (some 1000 entries, each at most [`ENTRY_MAX`]).
pub fn load(path: &Path) -> History {
    let Ok(text) = std::fs::read_to_string(path) else {
        return History::default();
    };
    let lines: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
    let from = lines.len().saturating_sub(History::LIMIT);
    let history = History::from_entries(lines[from..].iter().map(|l| unescaped(l)).collect());
    if lines.len() > History::LIMIT * 2 {
        let mut kept = String::new();
        for entry in history.entries() {
            kept.push_str(&escaped(entry));
            kept.push('\n');
        }
        // Beside the file, then over it: never a half-written history.
        let beside = path.with_extension("txt.new");
        if write_private(&beside, kept.as_bytes(), false).is_ok() {
            let _ = std::fs::rename(&beside, path);
        }
    }
    history
}

/// Adds `entry` to the file at `path` (made with its folders, for the
/// user alone), as [`History::push`] keeps it: a blank one, one past
/// [`ENTRY_MAX`] and one equal to `last` (the entry before it) are not
/// written. Appended, so two consoles of one workspace both keep theirs.
pub fn append(path: &Path, entry: &str, last: Option<&str>) -> std::io::Result<()> {
    let entry = entry.trim_end();
    if entry.trim().is_empty() || entry.len() > ENTRY_MAX || last == Some(entry) {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut line = escaped(entry);
    line.push('\n');
    write_private(path, line.as_bytes(), true)
}

/// Writes for the user alone (0600 on Unix: what was typed into a console
/// is nobody else's), appending or anew.
fn write_private(path: &Path, bytes: &[u8], append: bool) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.create(true);
    if append {
        options.append(true);
    } else {
        options.write(true).truncate(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_and_down_walk_and_give_the_draft_back() {
        let mut h = History::default();
        assert_eq!(h.up("x"), None);
        h.push("a = 1");
        h.push("for i in range(3):\n    print(i)\n");
        h.push("for i in range(3):\n    print(i)");
        h.push("   ");
        assert_eq!(h.entries().len(), 2, "{:?}", h.entries());
        assert_eq!(
            h.up("dra").as_deref(),
            Some("for i in range(3):\n    print(i)")
        );
        assert_eq!(h.up("ignored").as_deref(), Some("a = 1"));
        assert_eq!(h.up("ignored"), None);
        assert!(h.walking());
        assert_eq!(
            h.down().as_deref(),
            Some("for i in range(3):\n    print(i)")
        );
        assert_eq!(h.down().as_deref(), Some("dra"));
        assert_eq!(h.down(), None);
        assert!(!h.walking());
    }

    #[test]
    fn the_oldest_go_past_the_limit() {
        let mut h = History::default();
        for i in 0..History::LIMIT + 5 {
            h.push(&format!("x = {i}"));
        }
        assert_eq!(h.entries().len(), History::LIMIT);
        assert_eq!(h.entries()[0], "x = 5");
        let again = History::from_entries(h.entries().to_vec());
        assert_eq!(again.entries(), h.entries());
    }

    #[test]
    fn a_history_is_kept_in_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(dir.path(), "python", Path::new("/home/me/my proj"));
        assert_eq!(
            path.parent().unwrap(),
            dir.path().join("console-history/python")
        );
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("my_proj-") && name.ends_with(".txt"));
        assert_eq!(load(&path), History::default());
        let block = "for i in range(3):\n    print('a\\n', i)";
        let mut last: Option<String> = None;
        for entry in ["x = 1", block, block, "   ", "y = '\\\\'\n"] {
            append(&path, entry, last.as_deref()).unwrap();
            if !entry.trim().is_empty() {
                last = Some(entry.trim_end().to_string());
            }
        }
        // Too long an entry is not kept.
        append(&path, &"z".repeat(ENTRY_MAX + 1), None).unwrap();
        let kept = load(&path);
        assert_eq!(kept.entries(), ["x = 1", block, "y = '\\\\'"]);
        // One line an entry.
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 3);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // A second console's entries land beside the first's.
        append(&path, "from_another = 2", None).unwrap();
        assert_eq!(load(&path).entries().len(), 4);
    }

    /// Every root its own file, whatever its characters, and a name any
    /// file system takes.
    #[test]
    fn each_root_has_a_file_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let of = |root: &str| file(dir.path(), "python", Path::new(root));
        assert_eq!(of("/w/a_b"), of("/w/a_b"));
        for (one, other) in [
            ("/w/a_b", "/w/a b"),
            ("/w/a/b", "/w/a_b"),
            ("/w/x/app", "/w/y/app"),
            ("/", "/_"),
        ] {
            assert_ne!(of(one), of(other), "{one} {other}");
        }
        for long in [
            format!("/w/{}", "deep/".repeat(200)),
            format!("/w/{}", "é".repeat(120)),
        ] {
            let path = of(&long);
            assert!(path.file_name().unwrap().len() < 100, "{path:?}");
            append(&path, "x = 1", None).unwrap();
            assert_eq!(load(&path).entries(), ["x = 1"]);
        }
    }

    /// What is typed while an entry runs is in no history: not when it is
    /// entered then, not when Enter comes after the end, not as a part of
    /// a longer entry; the next one is again.
    #[test]
    fn what_is_typed_while_an_entry_runs_is_not_remembered() {
        let mut typed = Typed::default();
        // Typed and entered at rest.
        typed.changed(false, false);
        assert!(typed.entered(false));
        typed.reset();
        // A password for a child's own prompt, entered while it runs.
        typed.changed(true, false);
        assert!(!typed.entered(true));
        typed.reset();
        // Typed while it runs, entered (or edited) once it ended.
        typed.changed(true, false);
        typed.changed(false, false);
        assert!(!typed.entered(false));
        typed.reset();
        // Typed at rest, entered while one runs.
        typed.changed(false, false);
        assert!(!typed.entered(true));
        typed.reset();
        // Its first line entered while one ran: `hunter2(` needs more.
        assert!(!typed.entered(true));
        typed.changed(false, false);
        assert!(!typed.entered(false));
        typed.reset();
        // Taken back before the end: what is typed after counts anew.
        typed.changed(true, false);
        typed.changed(true, true);
        typed.changed(false, false);
        assert!(typed.entered(false));
    }

    #[test]
    fn the_file_stays_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(dir.path(), "python", Path::new("/w"));
        let mut text = String::new();
        for i in 0..History::LIMIT * 2 + 7 {
            text.push_str(&format!("x = {i}\n"));
        }
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &text).unwrap();
        let kept = load(&path);
        assert_eq!(kept.entries().len(), History::LIMIT);
        assert_eq!(kept.entries()[0], format!("x = {}", History::LIMIT + 7));
        // Written again with the entries kept.
        let again = std::fs::read_to_string(&path).unwrap();
        assert_eq!(again.lines().count(), History::LIMIT);
        assert_eq!(load(&path).entries(), kept.entries());
        // A file within twice the limit is left as it is.
        append(&path, "one more", None).unwrap();
        load(&path);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap().lines().count(),
            History::LIMIT + 1
        );
    }
}
