//! The plain parts of what vim mode's newer effects ask of the app: a
//! path `gf`, `:r` and `:tabedit` name, a command line run through the
//! shell (`:{range}!cmd`, `:r !cmd`), `:ls`'s lines and `:b`'s choice, the
//! gutter's numbers by `number` and `relativenumber`, `scrolloff`'s scroll
//! and the `z` commands' folds. The view's side is `editor/vim.rs`, the
//! workspace's `workspace/vim.rs`.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};
use weep_helix::ShellError;
use weep_settings::LineNumbers;
use weep_vim::FoldCmd;

// ---- paths ------------------------------------------------------------------

/// The file `name` stands for, as `gf` and `:r` look for it: `~` the home
/// folder, an absolute path itself, else from the document's folder, then
/// from the workspace's root. None when no such file is there.
pub fn resolve(
    name: &str,
    dir: Option<&Path>,
    root: Option<&Path>,
    home: Option<&Path>,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let tilde = match (name.strip_prefix('~'), home) {
        (Some(""), Some(home)) => Some(home.to_path_buf()),
        (Some(rest), Some(home)) if rest.starts_with(['/', '\\']) => Some(home.join(&rest[1..])),
        _ => None,
    };
    if let Some(path) = tilde {
        return exists(&path).then_some(path);
    }
    let path = Path::new(name);
    if path.is_absolute() {
        return exists(path).then(|| path.to_path_buf());
    }
    [dir, root]
        .into_iter()
        .flatten()
        .map(|base| base.join(path))
        .find(|p| exists(p))
}

/// `:r {file}`'s text: the file found as [`resolve`] finds it, or Vim's
/// error.
pub fn read_file(
    name: &str,
    dir: Option<&Path>,
    root: Option<&Path>,
    home: Option<&Path>,
) -> Result<String, String> {
    let path = resolve(name, dir, root, home, |p| p.is_file())
        .ok_or_else(|| format!("E484: Can't open file {name}"))?;
    let bytes = std::fs::read(&path).map_err(|_| format!("E484: Can't open file {name}"))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Where `gf`'s `file:line:column` puts the caret: the 1-based line and
/// column, each kept inside the text (the column on the line's last char,
/// as normal mode's caret).
pub fn line_column(buffer: &weep_text::Buffer, line: usize, column: Option<usize>) -> usize {
    let row = line
        .saturating_sub(1)
        .min(buffer.line_count().saturating_sub(1));
    let last = buffer.line_len(row).saturating_sub(1);
    let column = column.unwrap_or(1).saturating_sub(1).min(last);
    buffer.line_to_char(row) + column
}

/// `gf`'s error for a name found nowhere.
pub fn not_found(name: &str) -> String {
    format!("E447: Can't find file \"{name}\" in path")
}

/// `gx`'s address as the browser gets it: the links the app opens
/// anywhere (`http`, `https`, `mailto`, as the Markdown preview's), a bare
/// `www.` name as `https`. None for any other scheme.
pub fn url_to_open(url: &str) -> Option<String> {
    let url = url.trim();
    if crate::markdown_preview::openable_url(url) {
        return Some(url.to_string());
    }
    let www = url.len() > 4 && url[..4].eq_ignore_ascii_case("www.");
    (www && !url.contains(':')).then(|| format!("https://{url}"))
}

/// `gx`'s error for an address it does not open.
pub fn not_a_link(url: &str) -> String {
    format!("Not opened: {url} (only http, https and mailto links open)")
}

// ---- the shell --------------------------------------------------------------

/// How long a filter or `:r !cmd` may run before it is killed (estimate):
/// the engine waits for it on the main thread.
pub const SHELL_TIMEOUT: Duration = Duration::from_secs(10);

/// How often the run looks whether the command ended or ran out of time.
const TICK: Duration = Duration::from_millis(5);

/// The user's shell and its arguments for `line`: `$SHELL -c` on Unix
/// (`/bin/sh` without one), `cmd /C` on Windows.
pub fn shell_command(line: &str) -> (String, Vec<String>) {
    if cfg!(windows) {
        let comspec = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd".into());
        (comspec, vec!["/C".into(), line.into()])
    } else {
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/bin/sh".into());
        (shell, vec!["-c".into(), line.into()])
    }
}

/// Runs `line` through the user's shell in `cwd` with `input` on its
/// standard input: its standard output, or the message to show (Vim's
/// `shell returned N` with the standard error after it). A command still
/// running after `timeout` is killed, with what it started.
pub fn run_shell(line: &str, input: &str, cwd: &Path, timeout: Duration) -> Result<String, String> {
    let (program, args) = shell_command(line);
    run(&program, &args, input, cwd, timeout).map_err(ShellError::message)
}

/// [`run_shell`] for a key that may run several commands (Helix mode's, one
/// a selection): all of them together have [`SHELL_TIMEOUT`] from `began`,
/// the first one's start, and none is started past it.
pub fn run_shell_within(
    line: &str,
    input: &str,
    cwd: &Path,
    began: &Cell<Option<Instant>>,
    limit: Duration,
) -> Result<String, ShellError> {
    let start = began.get().unwrap_or_else(Instant::now);
    began.set(Some(start));
    let late = || {
        let limit = limit.as_secs_f32();
        ShellError::OutOfTime(format!("Stopped: the key's commands took over {limit} s"))
    };
    let left = limit.saturating_sub(start.elapsed());
    if left.is_zero() {
        return Err(late());
    }
    let (program, args) = shell_command(line);
    run(&program, &args, input, cwd, left).map_err(|e| match e {
        ShellError::OutOfTime(_) => late(),
        failed => failed,
    })
}

fn run(
    program: &str,
    args: &[String],
    input: &str,
    cwd: &Path,
    timeout: Duration,
) -> Result<String, ShellError> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    // A group of its own, so a kill reaches what the command started too.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .spawn()
        .map_err(|e| ShellError::Failed(format!("E282: Cannot run {program}: {e}")))?;
    // Written and read on threads of their own: a command that answers
    // before it has read everything must not stall the other pipe.
    let mut stdin = child.stdin.take();
    let text = input.to_string();
    std::thread::spawn(move || {
        if let Some(stdin) = stdin.as_mut() {
            let _ = stdin.write_all(text.as_bytes());
        }
    });
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut out = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut out);
            }
            let _ = tx.send(out);
        });
        rx
    };
    let stdout = read(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let stderr = read(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let deadline = Instant::now() + timeout;
    let timed_out = || {
        let after = timeout.as_secs_f32();
        ShellError::OutOfTime(format!("E485: Command timed out after {after} s"))
    };
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => break None,
        }
        if Instant::now() >= deadline {
            kill_group(child.id());
            let _ = child.kill();
            let _ = child.wait();
            return Err(timed_out());
        }
        std::thread::sleep(TICK);
    };
    // The shell ended; what it started may still hold a pipe, waited for
    // until the deadline.
    let mut outputs = [&stdout, &stderr].map(|rx| loop {
        match rx.recv_timeout(TICK) {
            Ok(out) => break Some(out),
            Err(RecvTimeoutError::Disconnected) => break Some(Vec::new()),
            Err(RecvTimeoutError::Timeout) if Instant::now() >= deadline => break None,
            Err(RecvTimeoutError::Timeout) => {}
        }
    });
    if outputs.iter().any(Option::is_none) {
        kill_group(child.id());
        return Err(timed_out());
    }
    let out = outputs[0].take().unwrap_or_default();
    let err = outputs[1].take().unwrap_or_default();
    shell_outcome(status.and_then(|s| s.code()), &out, &err).map_err(ShellError::Failed)
}

/// What a finished command gave: its standard output when it exited 0,
/// else `shell returned N` with its standard error on the same line.
pub fn shell_outcome(code: Option<i32>, out: &[u8], err: &[u8]) -> Result<String, String> {
    if code == Some(0) {
        return Ok(String::from_utf8_lossy(out).into_owned());
    }
    let mut message = match code {
        Some(code) => format!("shell returned {code}"),
        None => "shell was killed".to_string(),
    };
    let err = String::from_utf8_lossy(err);
    let words: Vec<&str> = err
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if !words.is_empty() {
        message.push_str(": ");
        message.push_str(&words.join(" "));
    }
    Err(message)
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Kills the process group `pid` leads (Unix), or the tree under it
/// (Windows, `taskkill /T`).
fn kill_group(pid: u32) {
    #[cfg(unix)]
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{pid}")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

// ---- :ls and :b -------------------------------------------------------------

/// One editor tab's document as `:ls` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BufferRow {
    /// Its number, kept for the session ([`number_buffers`]).
    pub number: usize,
    /// Its path as shown: from the workspace's root when inside it.
    pub name: String,
    /// `%`: the focused editor's.
    pub current: bool,
    /// `#`: the one shown before it.
    pub alternate: bool,
    /// `a` when a split shows it, else `h`.
    pub active: bool,
    pub read_only: bool,
    /// `+`: unsaved changes.
    pub modified: bool,
    /// The caret's line, 1-based.
    pub line: usize,
}

/// A row of `:ls` as Vim prints it: `  1 %a   "src/main.rs"` and the line
/// after the name, from the 40th column when the name leaves room.
pub fn ls_line(row: &BufferRow) -> String {
    let flag = |on: bool, c: char| if on { c } else { ' ' };
    let mut line = format!(
        "{:>3}{}{}{}{}{} \"{}\"",
        row.number,
        ' ',
        if row.current {
            '%'
        } else {
            flag(row.alternate, '#')
        },
        if row.active { 'a' } else { 'h' },
        flag(row.read_only, '='),
        flag(row.modified, '+'),
        row.name,
    );
    let width = line.chars().count();
    line.push_str(&" ".repeat(40usize.saturating_sub(width).max(1)));
    line.push_str(&format!("line {}", row.line));
    line
}

/// The numbers of the buffers `open` (in tab order), Vim's way: a buffer
/// keeps the number it was first given for the session, a new one takes
/// the next. `known` is every key numbered so far, in number order.
pub fn number_buffers<K: PartialEq + Clone>(known: &mut Vec<K>, open: &[K]) -> Vec<usize> {
    open.iter()
        .map(|key| match known.iter().position(|k| k == key) {
            Some(ix) => ix + 1,
            None => {
                known.push(key.clone());
                known.len()
            }
        })
        .collect()
}

/// `:b {arg}`'s buffer among `rows` (number, name): a number names its
/// buffer, a name the one buffer whose name is it or, failing that, the
/// one that contains it. Vim's error otherwise.
pub fn match_buffer(arg: &str, rows: &[(usize, &str)]) -> Result<usize, String> {
    let arg = arg.trim();
    if let Ok(n) = arg.parse::<usize>() {
        return rows
            .iter()
            .find(|(number, _)| *number == n)
            .map(|(number, _)| *number)
            .ok_or_else(|| format!("E86: Buffer {n} does not exist"));
    }
    let file_name = |name: &str| {
        Path::new(name)
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
    };
    let exact: Vec<usize> = rows
        .iter()
        .filter(|(_, name)| *name == arg || file_name(name).as_deref() == Some(arg))
        .map(|(n, _)| *n)
        .collect();
    let found = if exact.is_empty() {
        rows.iter()
            .filter(|(_, name)| name.contains(arg))
            .map(|(n, _)| *n)
            .collect()
    } else {
        exact
    };
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err(format!("E94: No matching buffer for {arg}")),
        _ => Err(format!("E93: More than one match for {arg}")),
    }
}

// ---- the gutter -------------------------------------------------------------

/// How the gutter numbers its rows with vim mode on: `relativenumber`
/// counts from the caret's row (that row absolute with `number`, else
/// `0`: the `bool`), neither option hides the numbers, `number` alone
/// leaves `editor.lineNumbers` as it is.
pub fn gutter_numbers(setting: LineNumbers, number: bool, relative: bool) -> (LineNumbers, bool) {
    match (number, relative) {
        (_, true) => (LineNumbers::Relative, !number),
        (false, false) => (LineNumbers::Off, false),
        (true, false) => (setting, false),
    }
}

/// The number the gutter shows on `row` with the caret on `caret`: its
/// distance under [`LineNumbers::Relative`] (the caret's own row absolute,
/// or `0` with `zero`), else its 1-based number.
pub fn number_text(numbers: LineNumbers, zero: bool, row: usize, caret: usize) -> String {
    match numbers {
        LineNumbers::Relative if row != caret => row.abs_diff(caret).to_string(),
        LineNumbers::Relative if zero => "0".to_string(),
        _ => (row + 1).to_string(),
    }
}

// ---- scrolloff --------------------------------------------------------------

/// `scrolloff`'s rows as far as a view of `rows` rows can keep them above
/// and below the caret's: at most half of it, as Vim's.
pub fn scrolloff_rows(scrolloff: usize, rows: usize) -> usize {
    scrolloff.min(rows.saturating_sub(1) / 2)
}

/// The scroll (pixels from the text's top) keeping the rows from `above`
/// (the top of the row `scrolloff` rows over the caret's) to `below` (the
/// bottom of the one as far under it) in a view `height` tall whose top
/// `covered` is hidden (the find bar's band, sticky lines); `y` itself when
/// they are in view.
pub fn scrolloff_y(y: f32, height: f32, covered: f32, above: f32, below: f32) -> f32 {
    if above < y + covered {
        above - covered
    } else if below > y + height {
        below - height
    } else {
        y
    }
}

/// Vim's room past the text's end: a view `height` tall whose top `covered`
/// is hidden scrolls until the last row, `lh` tall, is its first, the rows
/// under it empty (each with Vim's `~`).
pub fn overscroll(height: f32, covered: f32, lh: f32) -> f32 {
    (height - covered - lh).max(0.)
}

/// The mark Vim draws at the start of each row past the text's end.
pub const END_OF_BUFFER: &str = "~";

// ---- folds ------------------------------------------------------------------

/// The `z` commands on the folds: `folds` are the foldable blocks (head
/// row, last row; one per head row), `closed` the heads folded now, `row`
/// the caret's. The heads folded after `cmd`, sorted; None when the caret
/// is in no fold (Vim's `E490: No fold found`).
pub fn fold_heads(
    folds: &[(usize, usize)],
    closed: &[usize],
    row: usize,
    cmd: FoldCmd,
) -> Option<Vec<usize>> {
    let mut heads: BTreeSet<usize> = closed.iter().copied().collect();
    // The folds the caret's row is in, the outermost first.
    let mut around: Vec<(usize, usize)> = folds
        .iter()
        .copied()
        .filter(|&(start, end)| start <= row && row <= end)
        .collect();
    around.sort_by_key(|&(start, end)| (start, std::cmp::Reverse(end)));
    let on_closed = around.iter().any(|f| heads.contains(&f.0));
    let open = |heads: &mut BTreeSet<usize>, recursive: bool| {
        // The outermost closed one is what the caret's row shows; `zO`
        // opens it with every fold round the row and every fold inside it.
        let Some(&(start, end)) = around.iter().find(|f| heads.contains(&f.0)) else {
            return;
        };
        if !recursive {
            heads.remove(&start);
            return;
        }
        for &(s, e) in folds {
            if (s <= row && row <= e) || (start <= s && e <= end) {
                heads.remove(&s);
            }
        }
    };
    let close = |heads: &mut BTreeSet<usize>, recursive: bool| {
        if recursive {
            heads.extend(around.iter().map(|f| f.0));
        } else if let Some(f) = around.iter().rev().find(|f| !heads.contains(&f.0)) {
            // The innermost still open: on a closed fold, the one around it.
            heads.insert(f.0);
        }
    };
    match cmd {
        FoldCmd::OpenAll => return Some(Vec::new()),
        FoldCmd::CloseAll => {
            return Some(
                folds
                    .iter()
                    .map(|f| f.0)
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
            )
        }
        _ if around.is_empty() => return None,
        FoldCmd::Open { recursive } => open(&mut heads, recursive),
        FoldCmd::Close { recursive } => close(&mut heads, recursive),
        FoldCmd::Toggle { recursive } if on_closed => open(&mut heads, recursive),
        FoldCmd::Toggle { recursive } => close(&mut heads, recursive),
    }
    Some(heads.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_found_from_the_documents_folder_then_the_root() {
        let there = |paths: &'static [&'static str]| {
            move |p: &Path| paths.iter().any(|q| Path::new(q) == p)
        };
        let dir = Path::new("/w/src");
        let root = Path::new("/w");
        let home = Path::new("/home/u");
        let both = there(&[
            "/w/src/a.rs",
            "/w/a.rs",
            "/w/b.rs",
            "/home/u/n.txt",
            "/abs/c.rs",
        ]);
        let found = |name| resolve(name, Some(dir), Some(root), Some(home), both);
        assert_eq!(found("a.rs"), Some(PathBuf::from("/w/src/a.rs")));
        assert_eq!(found("b.rs"), Some(PathBuf::from("/w/b.rs")));
        assert_eq!(found("~/n.txt"), Some(PathBuf::from("/home/u/n.txt")));
        assert_eq!(found("~"), None);
        #[cfg(unix)]
        assert_eq!(found("/abs/c.rs"), Some(PathBuf::from("/abs/c.rs")));
        assert_eq!(found("nope.rs"), None);
        assert_eq!(found("  "), None);
        // No document folder (an untitled document): the root alone.
        assert_eq!(
            resolve("a.rs", None, Some(root), None, both),
            Some(PathBuf::from("/w/a.rs"))
        );
        assert_eq!(not_found("x.rs"), "E447: Can't find file \"x.rs\" in path");
    }

    #[test]
    fn gf_puts_the_caret_at_the_line_and_column() {
        let b = weep_text::Buffer::new("ab\ncdef\n\nx");
        assert_eq!(line_column(&b, 2, Some(3)), 5);
        assert_eq!(line_column(&b, 2, None), 3);
        // Past the line's end: its last char; past the text's: its last line.
        assert_eq!(line_column(&b, 2, Some(40)), 6);
        assert_eq!(line_column(&b, 3, Some(4)), 8);
        assert_eq!(line_column(&b, 99, Some(1)), 9);
        assert_eq!(line_column(&b, 0, Some(0)), 0);
    }

    #[cfg(unix)]
    #[test]
    fn a_keys_commands_share_one_limit() {
        let began = Cell::new(None);
        let dir = std::env::temp_dir();
        let limit = Duration::from_millis(600);
        let run = |line: &str| run_shell_within(line, "", &dir, &began, limit);
        assert_eq!(run("echo a"), Ok("a\n".into()));
        assert!(matches!(run("exit 3"), Err(ShellError::Failed(_))));
        let start = Instant::now();
        assert!(matches!(run("sleep 30"), Err(ShellError::OutOfTime(_))));
        // Nothing more is started once the time is up.
        assert!(matches!(run("sleep 30"), Err(ShellError::OutOfTime(_))));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn gx_opens_only_web_and_mail_addresses() {
        assert_eq!(
            url_to_open("https://a.org/x"),
            Some("https://a.org/x".into())
        );
        assert_eq!(url_to_open("mailto:a@b.c"), Some("mailto:a@b.c".into()));
        assert_eq!(
            url_to_open("www.a.org/x"),
            Some("https://www.a.org/x".into())
        );
        assert_eq!(url_to_open("file:///etc/passwd"), None);
        assert_eq!(url_to_open("javascript:alert(1)"), None);
        assert_eq!(url_to_open("www"), None);
    }

    #[test]
    fn read_file_reads_or_says_why_not() {
        let dir = std::env::temp_dir().join(format!("weep-vim-read-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("r.txt"), "one\ntwo\n").unwrap();
        assert_eq!(
            read_file("r.txt", Some(&dir), None, None),
            Ok("one\ntwo\n".into())
        );
        assert_eq!(
            read_file("gone.txt", Some(&dir), None, None),
            Err("E484: Can't open file gone.txt".into())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_finished_command_gives_its_output_or_its_error() {
        assert_eq!(shell_outcome(Some(0), b"A\n", b"warn"), Ok("A\n".into()));
        assert_eq!(
            shell_outcome(Some(2), b"", b"sort: bad\n  option\n"),
            Err("shell returned 2: sort: bad option".into())
        );
        assert_eq!(
            shell_outcome(Some(1), b"", b""),
            Err("shell returned 1".into())
        );
        assert_eq!(
            shell_outcome(None, b"", b""),
            Err("shell was killed".into())
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_shell_filters_and_is_cut_off() {
        let sh = |line: &str, input: &str, timeout| {
            run(
                "/bin/sh",
                &["-c".into(), line.into()],
                input,
                &std::env::temp_dir(),
                timeout,
            )
        };
        let long = Duration::from_secs(10);
        assert_eq!(sh("tr a-z A-Z", "abc\n", long), Ok("ABC\n".into()));
        assert_eq!(
            sh("echo oops >&2; exit 3", "", long),
            Err(ShellError::Failed("shell returned 3: oops".into()))
        );
        // A command that runs on is killed, with what it started, at the
        // timeout; the answer does not wait for it.
        let start = Instant::now();
        let out = sh("sleep 5 & sleep 5", "", Duration::from_millis(200));
        assert!(out
            .unwrap_err()
            .message()
            .starts_with("E485: Command timed out"));
        assert!(start.elapsed() < Duration::from_secs(3));
        assert!(run("/no/such/shell", &[], "", &std::env::temp_dir(), long)
            .unwrap_err()
            .message()
            .starts_with("E282: Cannot run /no/such/shell"));
    }

    fn row(number: usize, name: &str) -> BufferRow {
        BufferRow {
            number,
            name: name.into(),
            current: false,
            alternate: false,
            active: false,
            read_only: false,
            modified: false,
            line: 1,
        }
    }

    #[test]
    fn ls_lines_as_vim_prints_them() {
        let main = BufferRow {
            current: true,
            active: true,
            line: 12,
            ..row(1, "src/main.rs")
        };
        assert_eq!(
            ls_line(&main),
            "  1 %a   \"src/main.rs\"                  line 12"
        );
        let lib = BufferRow {
            alternate: true,
            modified: true,
            ..row(2, "src/lib.rs")
        };
        assert_eq!(
            ls_line(&lib),
            "  2 #h + \"src/lib.rs\"                   line 1"
        );
        let ro = BufferRow {
            read_only: true,
            ..row(13, "a/very/long/path/to/some/file/deep/inside.rs")
        };
        assert_eq!(
            ls_line(&ro),
            " 13  h=  \"a/very/long/path/to/some/file/deep/inside.rs\" line 1"
        );
    }

    #[test]
    fn buffers_keep_their_numbers() {
        let mut known = Vec::new();
        assert_eq!(number_buffers(&mut known, &["a", "b"]), vec![1, 2]);
        // `a` closed, `c` opened, the tabs reordered: the numbers stay.
        assert_eq!(number_buffers(&mut known, &["c", "b"]), vec![3, 2]);
        assert_eq!(number_buffers(&mut known, &["a", "c"]), vec![1, 3]);
    }

    #[test]
    fn b_finds_one_buffer() {
        let rows = [
            (1, "src/main.rs"),
            (2, "src/lib.rs"),
            (4, "tests/lib.rs"),
            (5, "main"),
        ];
        assert_eq!(match_buffer("2", &rows), Ok(2));
        assert_eq!(
            match_buffer("3", &rows),
            Err("E86: Buffer 3 does not exist".into())
        );
        assert_eq!(match_buffer("tests", &rows), Ok(4));
        assert_eq!(match_buffer("src/lib", &rows), Ok(2));
        assert_eq!(
            match_buffer("lib", &rows),
            Err("E93: More than one match for lib".into())
        );
        assert_eq!(
            match_buffer("nothing", &rows),
            Err("E94: No matching buffer for nothing".into())
        );
        // A whole name or file name wins over the names containing it.
        assert_eq!(match_buffer("main", &rows), Ok(5));
        assert_eq!(match_buffer("main.rs", &rows), Ok(1));
    }

    #[test]
    fn the_gutter_by_number_and_relativenumber() {
        use LineNumbers::*;
        assert_eq!(gutter_numbers(On, true, false), (On, false));
        // `editor.lineNumbers` stays the user's while `number` is Vim's default.
        assert_eq!(gutter_numbers(Relative, true, false), (Relative, false));
        assert_eq!(gutter_numbers(On, true, true), (Relative, false));
        assert_eq!(gutter_numbers(On, false, true), (Relative, true));
        assert_eq!(gutter_numbers(On, false, false), (Off, false));
        // `number relativenumber`: the caret's row absolute, the rest by distance.
        assert_eq!(number_text(Relative, false, 9, 9), "10");
        assert_eq!(number_text(Relative, false, 6, 9), "3");
        assert_eq!(number_text(Relative, false, 12, 9), "3");
        // `relativenumber` alone: the caret's row is 0.
        assert_eq!(number_text(Relative, true, 9, 9), "0");
        assert_eq!(number_text(Relative, true, 10, 9), "1");
        assert_eq!(number_text(On, false, 6, 9), "7");
    }

    #[test]
    fn the_last_row_scrolls_to_the_top() {
        // A view of 10 rows: 9 empty ones under the last.
        assert_eq!(overscroll(220., 0., 22.), 198.);
        // The find bar's band covers 52 px of it.
        assert_eq!(overscroll(220., 52., 22.), 146.);
        // A view shorter than a row has no room.
        assert_eq!(overscroll(10., 0., 22.), 0.);
    }

    #[test]
    fn scrolloff_keeps_rows_round_the_caret() {
        assert_eq!(scrolloff_rows(5, 40), 5);
        // At most half the view: the caret stays in its middle.
        assert_eq!(scrolloff_rows(999, 41), 20);
        assert_eq!(scrolloff_rows(999, 40), 19);
        assert_eq!(scrolloff_rows(3, 0), 0);
        // A view of 100 px scrolled to 200: the context from 210 to 260 is
        // in it; from 150 the view goes up to it, to 310 down.
        assert_eq!(scrolloff_y(200., 100., 0., 210., 260.), 200.);
        assert_eq!(scrolloff_y(200., 100., 0., 150., 260.), 150.);
        assert_eq!(scrolloff_y(200., 100., 0., 210., 290.), 200.);
        assert_eq!(scrolloff_y(200., 100., 0., 210., 310.), 210.);
        // The find bar's band covers the view's top 20 px.
        assert_eq!(scrolloff_y(200., 100., 20., 210., 260.), 190.);
    }

    #[test]
    fn the_z_commands_on_the_folds() {
        // 0..=20 holds 2..=10 (which holds 4..=6) and 12..=18.
        let folds = [(0, 20), (2, 10), (4, 6), (12, 18)];
        let z = |closed: &[usize], row, cmd| fold_heads(&folds, closed, row, cmd);
        let open = |recursive| FoldCmd::Open { recursive };
        let close = |recursive| FoldCmd::Close { recursive };
        let toggle = |recursive| FoldCmd::Toggle { recursive };
        // zc: the innermost open fold; on a closed one, the fold round it.
        assert_eq!(z(&[], 5, close(false)), Some(vec![4]));
        assert_eq!(z(&[4], 4, close(false)), Some(vec![2, 4]));
        assert_eq!(z(&[2, 4], 2, close(false)), Some(vec![0, 2, 4]));
        // zC: every fold round the caret.
        assert_eq!(z(&[], 5, close(true)), Some(vec![0, 2, 4]));
        // zo: the outermost closed one, what the row shows; zO all of them.
        assert_eq!(z(&[0, 2, 4], 0, open(false)), Some(vec![2, 4]));
        assert_eq!(z(&[2, 4], 2, open(false)), Some(vec![4]));
        assert_eq!(z(&[2, 4, 12], 2, open(true)), Some(vec![12]));
        assert_eq!(z(&[0, 4, 12], 0, open(true)), Some(vec![]));
        // za, zA.
        assert_eq!(z(&[2], 2, toggle(false)), Some(vec![]));
        assert_eq!(z(&[], 13, toggle(false)), Some(vec![12]));
        assert_eq!(z(&[0, 2, 4], 0, toggle(true)), Some(vec![]));
        assert_eq!(z(&[], 13, toggle(true)), Some(vec![0, 12]));
        // zR, zM.
        assert_eq!(z(&[2, 12], 30, FoldCmd::OpenAll), Some(vec![]));
        assert_eq!(z(&[], 30, FoldCmd::CloseAll), Some(vec![0, 2, 4, 12]));
        // No fold round the caret.
        assert_eq!(z(&[], 30, close(false)), None);
        assert_eq!(z(&[], 30, open(true)), None);
    }
}
