//! Vim mode's vimrc and its state between runs, for the one [`Vim`] of the
//! app (`crate::vim`'s global, which every window shares):
//!
//! - **The vimrc**: `weep.vim.rcFile` if set, else `vimrc` in WEEP's config
//!   folder, else `~/.ideavimrc` (Fleet's plugin is IdeaVim's engine, so an
//!   IdeaVim file mostly fits); never `~/.vimrc`, full of what WEEP cannot
//!   run ([`rc_file`]). It is sourced at the start with vim mode on, and
//!   again whenever the mode turns on or the file changes (the settings'
//!   once-a-second poll asks [`tick`]), the old mappings cleared first. Its
//!   errors are told once a load, in a notification ([`error_summary`]).
//!   `weep/vim/edit-rc` and `weep/vim/reload-rc` are `workspace/vim_rc.rs`'.
//! - **The state** (Vim's viminfo, in the engine's own text): `vim-state` in
//!   WEEP's config folder is read after the vimrc, the first time vim mode
//!   is on with `weep.vim.persistState`, and written back atomically at the
//!   quit and every minute while it changed ([`should_save`]). Only a run
//!   that read it writes it, so a run with the mode off never wipes it.
//!
//! With vim mode off nothing here reads or writes a file.

use crate::settings::AppSettings;
use gpui::{App, Global};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use weep_vim::Vim;

/// How often the state is looked at for a write while WEEP runs.
const SAVE_EVERY: Duration = Duration::from_secs(60);

/// The error lines a notification shows at most, "and N more" counting as one
/// (the toast's text is three lines).
const SHOWN_ERRORS: usize = 3;

/// The state's file in WEEP's config folder.
const STATE_FILE: &str = "vim-state";

/// The vimrc's name in WEEP's config folder.
const RC_NAME: &str = "vimrc";

/// Where `~` (or a relative path) in `weep.vim.rcFile` points: the home
/// folder, else WEEP's config folder. None when the folder it needs is
/// unknown.
pub fn expand(path: &str, home: Option<&Path>, config: Option<&Path>) -> Option<PathBuf> {
    let rest = path
        .strip_prefix("~/")
        .or_else(|| path.strip_prefix("~\\").filter(|_| cfg!(windows)));
    if path == "~" {
        return home.map(Path::to_path_buf);
    }
    if let Some(rest) = rest {
        return home.map(|h| h.join(rest));
    }
    let p = PathBuf::from(path);
    if p.is_absolute() {
        Some(p)
    } else {
        config.map(|c| c.join(p))
    }
}

/// The vimrc vim mode sources: `setting` (`weep.vim.rcFile`) when given,
/// whether or not it is there yet; else `vimrc` in WEEP's config folder,
/// else `~/.ideavimrc`, whichever `exists` first. Never `~/.vimrc`.
pub fn rc_file(
    setting: Option<&str>,
    config: Option<&Path>,
    home: Option<&Path>,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if let Some(setting) = setting {
        return expand(setting, home, config);
    }
    let own = config.map(|c| c.join(RC_NAME));
    let idea = home.map(|h| h.join(".ideavimrc"));
    [own, idea].into_iter().flatten().find(|p| exists(p))
}

/// The file `weep/vim/edit-rc` opens: the one sourced, else a new `vimrc`
/// in WEEP's config folder.
pub fn rc_file_to_edit(
    setting: Option<&str>,
    config: Option<&Path>,
    home: Option<&Path>,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    rc_file(setting, config, home, exists).or_else(|| config.map(|c| c.join(RC_NAME)))
}

/// `path` as the user wrote it, the home folder as `~`.
pub(crate) fn shown(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => path.display().to_string(),
    }
}

/// The notification for a load of `path` that gave `errors` (the engine's
/// `"line N: message"`): its title, naming the file and the count, and its
/// text, the first lines and how many more. None without errors.
pub fn error_summary(
    path: &Path,
    home: Option<&Path>,
    errors: &[String],
) -> Option<(String, String)> {
    let n = errors.len();
    if n == 0 {
        return None;
    }
    let noun = if n == 1 { "error" } else { "errors" };
    let title = format!("{n} {noun} in {}", shown(path, home));
    let first = if n <= SHOWN_ERRORS {
        n
    } else {
        SHOWN_ERRORS - 1
    };
    let mut lines: Vec<String> = errors[..first].to_vec();
    if first < n {
        lines.push(format!("and {} more", n - first));
    }
    Some((title, lines.join("\n")))
}

/// Whether the state's text `now` is to be written, `saved` being what the
/// file holds as far as this run knows (None: not known, so written).
pub fn should_save(saved: Option<&str>, now: &str) -> bool {
    saved != Some(now)
}

/// Whether the minute between looks at the state has passed since `last`.
pub fn save_due(last: Instant, now: Instant) -> bool {
    now.saturating_duration_since(last) >= SAVE_EVERY
}

/// Writes `now` to `path` if [`should_save`] says so, replacing the file
/// whole (a kill mid-write leaves the old one), its folder made if need
/// be. Whether it wrote.
pub fn save_to(path: &Path, saved: Option<&str>, now: &str) -> std::io::Result<bool> {
    if !should_save(saved, now) {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::layout::write_atomically(path, now)?;
    Ok(true)
}

/// A file's modification time, for the change look.
pub(crate) fn stamp(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// What a notification says of a load.
#[derive(Clone, Debug)]
pub struct Notice {
    pub title: String,
    pub text: String,
}

/// What a load found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Loaded {
    /// Vim mode is off: nothing was read.
    Off,
    /// No vimrc: the mappings were cleared and nothing sourced.
    Missing,
    /// `path` was sourced, with that many errors.
    Sourced { path: PathBuf, errors: usize },
}

/// A modal mode's state file between runs, vim's or Helix mode's: read
/// once a run, and only by a run that read it (or found none) written.
#[derive(Default)]
pub(crate) struct Kept {
    /// The file was looked for this run.
    looked: bool,
    /// It was read (or is not there yet): only then is it written.
    restored: bool,
    /// What it holds as far as this run knows.
    saved: Option<String>,
    /// The last look at the state for a periodic write.
    last_save: Option<Instant>,
    /// The last write's error, said once.
    write_error: Option<String>,
}

impl Kept {
    /// The file was not looked for yet.
    pub fn unread(&self) -> bool {
        !self.looked
    }

    /// Whether the state may be written: a run that never read it does not.
    pub fn restored(&self) -> bool {
        self.restored
    }

    /// The first look at `path`: its text, if there is one, for the engine
    /// (its state then goes to [`Kept::known`]). None when it cannot be
    /// read: this run will not write over it.
    pub fn read(&mut self, path: &Path) -> Option<Option<String>> {
        self.looked = true;
        match std::fs::read_to_string(path) {
            Ok(text) => Some(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(None),
            Err(e) => {
                eprintln!("weep: {}: {e}; not read, and not written", path.display());
                None
            }
        }
    }

    /// There is no folder for the file: not looked for again.
    pub fn nowhere(&mut self) {
        self.looked = true;
    }

    /// The engine took the file's text, or there was none: what it writes
    /// now stands for the file, so a run that changes nothing writes
    /// nothing. A text it does not know (`taken` false: a newer WEEP's
    /// format) stays on the disk as it is: this run will not write over it.
    pub fn known(&mut self, path: &Path, taken: bool, now: String) {
        if !taken {
            eprintln!(
                "weep: {}: not a format this WEEP knows; not read, and not written",
                path.display()
            );
            return;
        }
        self.restored = true;
        self.saved = Some(now);
    }

    /// Whether a minute has passed since the last periodic look.
    pub fn due(&mut self) -> bool {
        let now = Instant::now();
        match self.last_save {
            None => {
                self.last_save = Some(now);
                false
            }
            Some(last) if save_due(last, now) => {
                self.last_save = Some(now);
                true
            }
            Some(_) => false,
        }
    }

    /// Writes `now` to `path` if it changed; an error is said once.
    pub fn write(&mut self, path: &Path, now: String, whose: &str) {
        match save_to(path, self.saved.as_deref(), &now) {
            Ok(_) => {
                self.saved = Some(now);
                self.write_error = None;
            }
            Err(e) => {
                let error = format!("{}: {e}", path.display());
                if self.write_error.as_ref() != Some(&error) {
                    eprintln!("weep: cannot save {whose} state: {error}");
                    self.write_error = Some(error);
                }
            }
        }
    }
}

/// The vimrc and state's bookkeeping, one for the app.
#[derive(Default)]
struct RcState {
    /// Vim mode was on at the last look.
    on: bool,
    /// The vimrc last sourced (None: none was found) and its time then.
    sourced: Option<(Option<PathBuf>, Option<SystemTime>)>,
    /// `vim-state`'s.
    kept: Kept,
    /// A load's errors waiting for a workspace window to tell them.
    notice: Option<Notice>,
}

impl Global for RcState {}

/// The vimrc for the current settings.
pub fn current_rc_file(cx: &App) -> Option<PathBuf> {
    let setting = cx
        .try_global::<AppSettings>()
        .and_then(|s| s.settings.weep_vim_rc_file());
    let config = weep_settings::weep_config_dir();
    let home = crate::open_path::home();
    rc_file(
        setting.as_deref(),
        config.as_deref(),
        home.as_deref(),
        Path::is_file,
    )
}

/// The file `weep/vim/edit-rc` opens for the current settings.
pub fn rc_file_for_edit(cx: &App) -> Option<PathBuf> {
    let setting = cx
        .try_global::<AppSettings>()
        .and_then(|s| s.settings.weep_vim_rc_file());
    let config = weep_settings::weep_config_dir();
    let home = crate::open_path::home();
    rc_file_to_edit(
        setting.as_deref(),
        config.as_deref(),
        home.as_deref(),
        Path::is_file,
    )
}

fn persist_on(cx: &App) -> bool {
    cx.try_global::<AppSettings>()
        .is_some_and(|s| s.settings.weep_vim_persist_state())
}

fn state_file() -> Option<PathBuf> {
    weep_settings::weep_config_dir().map(|d| d.join(STATE_FILE))
}

/// At the start, after the settings: the vimrc and the state when vim mode
/// is on, and the state's write at the quit.
pub fn init(cx: &mut App) {
    cx.set_global(RcState::default());
    tick(cx);
    cx.on_app_quit(|cx| {
        save(cx);
        async {}
    })
    .detach();
}

/// The settings' poll, once a second: vim mode turned on or the vimrc
/// changed (written, created, removed, another file named) sources it
/// again; the state is read the first time it may be, and written once a
/// minute while it changed; a load's errors are told once a window is there.
pub fn tick(cx: &mut App) {
    // Read first: the global is taken mutably only when something is to do.
    let Some(state) = cx.try_global::<RcState>() else {
        return;
    };
    if !crate::vim::enabled(cx) {
        if state.on {
            cx.global_mut::<RcState>().on = false;
        }
        return;
    }
    let file = current_rc_file(cx);
    let now = (file.clone(), file.as_deref().and_then(stamp));
    if !state.on || state.sourced.as_ref() != Some(&now) {
        load(cx);
    }
    if cx.global::<RcState>().kept.unread() && persist_on(cx) {
        restore(cx);
    }
    if cx.global_mut::<RcState>().kept.due() {
        save(cx);
    }
    flush_notice(cx);
}

/// Sources the vimrc again, its old mappings cleared first; its errors go
/// on stderr and into the notice. What it found.
pub fn load(cx: &mut App) -> Loaded {
    if !crate::vim::enabled(cx) {
        return Loaded::Off;
    }
    let file = current_rc_file(cx);
    let stamp_then = file.as_deref().and_then(stamp);
    let text = file.as_deref().map(std::fs::read_to_string);
    let errors = crate::vim::with(cx, |vim: &mut Vim, _| {
        vim.clear_mappings();
        match &text {
            Some(Ok(text)) => vim.source(text),
            Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Some(Err(e)) => vec![format!("cannot read the file: {e}")],
            None => Vec::new(),
        }
    });
    let state = cx.global_mut::<RcState>();
    state.on = true;
    state.sourced = Some((file.clone(), stamp_then));
    let Some(path) = file.filter(|_| {
        text.as_ref()
            .is_some_and(|t| t.is_ok() || !errors.is_empty())
    }) else {
        return Loaded::Missing;
    };
    for e in &errors {
        eprintln!("weep: {}: {e}", path.display());
    }
    let home = crate::open_path::home();
    state.notice =
        error_summary(&path, home.as_deref(), &errors).map(|(title, text)| Notice { title, text });
    Loaded::Sourced {
        errors: errors.len(),
        path,
    }
}

/// The notice of the last load, taken (`workspace/vim_rc.rs` shows it in
/// the window that asked for a reload).
pub fn take_notice(cx: &mut App) -> Option<Notice> {
    cx.default_global::<RcState>().notice.take()
}

/// Tells the waiting notice in a workspace window, if one is open; else it
/// waits for the next look.
fn flush_notice(cx: &mut App) {
    if cx.global::<RcState>().notice.is_none() {
        return;
    }
    let window = cx
        .active_window()
        .into_iter()
        .chain(cx.windows())
        .find_map(|w| w.downcast::<crate::workspace::Workspace>());
    let Some(window) = window else {
        return;
    };
    let Some(notice) = take_notice(cx) else {
        return;
    };
    let _ = window.update(cx, |this, _, cx| this.vim_rc_notice(notice, cx));
}

/// Reads `vim-state` into the engine (once a run, after the vimrc). An
/// unreadable file is left alone: this run will not write over it.
fn restore(cx: &mut App) {
    let Some(path) = state_file() else {
        cx.global_mut::<RcState>().kept.nowhere();
        return;
    };
    let Some(text) = cx.global_mut::<RcState>().kept.read(&path) else {
        return;
    };
    let (taken, now) = crate::vim::with(cx, |vim, _| {
        // An empty file holds nothing to keep.
        let text = text.filter(|t| !t.is_empty());
        (text.is_none_or(|t| vim.restore(&t)), vim.persist())
    });
    cx.global_mut::<RcState>().kept.known(&path, taken, now);
}

/// Writes the state if it changed, while vim mode and `persistState` are on
/// and the file was read this run.
fn save(cx: &mut App) {
    let read = cx
        .try_global::<RcState>()
        .is_some_and(|s| s.kept.restored());
    if !read || !persist_on(cx) {
        return;
    }
    let Some(path) = state_file() else {
        return;
    };
    let now = crate::vim::with(cx, |vim, _| vim.persist());
    cx.global_mut::<RcState>().kept.write(&path, now, "vim's");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn which_vimrc() {
        let config = p("/cfg/weep");
        let home = p("/home/u");
        let (c, h) = (Some(config.as_path()), Some(home.as_path()));
        let none = |_: &Path| false;
        let all = |_: &Path| true;
        let idea_only = |q: &Path| q.ends_with(".ideavimrc");
        // The setting wins, there or not, `~` and relative paths expanded.
        assert_eq!(
            rc_file(Some("~/my.vim"), c, h, none),
            Some(p("/home/u/my.vim"))
        );
        assert_eq!(rc_file(Some("~"), c, h, none), Some(p("/home/u")));
        assert_eq!(rc_file(Some("rc/x"), c, h, all), Some(p("/cfg/weep/rc/x")));
        assert_eq!(rc_file(Some("/etc/v"), c, h, all), Some(p("/etc/v")));
        assert_eq!(rc_file(Some("~/v"), c, None, all), None);
        // WEEP's own, then IdeaVim's; never Vim's.
        assert_eq!(rc_file(None, c, h, all), Some(p("/cfg/weep/vimrc")));
        assert_eq!(
            rc_file(None, c, h, idea_only),
            Some(p("/home/u/.ideavimrc"))
        );
        assert_eq!(rc_file(None, c, h, |q: &Path| q.ends_with(".vimrc")), None);
        assert_eq!(rc_file(None, c, h, none), None);
        assert_eq!(rc_file(None, None, h, all), Some(p("/home/u/.ideavimrc")));
        // Edit: the one in use, else a new one in WEEP's folder.
        assert_eq!(
            rc_file_to_edit(None, c, h, idea_only),
            Some(p("/home/u/.ideavimrc"))
        );
        assert_eq!(
            rc_file_to_edit(None, c, h, none),
            Some(p("/cfg/weep/vimrc"))
        );
        assert_eq!(
            rc_file_to_edit(Some("~/v"), c, h, none),
            Some(p("/home/u/v"))
        );
        assert_eq!(rc_file_to_edit(None, None, None, none), None);
    }

    #[test]
    fn errors_are_summed_up() {
        let home = p("/home/u");
        let rc = p("/home/u/.ideavimrc");
        let errors = |n: usize| -> Vec<String> {
            (1..=n)
                .map(|i| format!("line {i}: E492: Not an editor command: x{i}"))
                .collect()
        };
        assert_eq!(error_summary(&rc, Some(&home), &[]), None);
        let (title, text) = error_summary(&rc, Some(&home), &errors(1)).unwrap();
        assert_eq!(
            title,
            format!("1 error in ~{}.ideavimrc", std::path::MAIN_SEPARATOR)
        );
        assert_eq!(text, "line 1: E492: Not an editor command: x1");
        let (_, text) = error_summary(&rc, Some(&home), &errors(3)).unwrap();
        assert_eq!(text.lines().count(), 3);
        assert!(text.ends_with("x3"));
        let (title, text) = error_summary(&rc, None, &errors(7)).unwrap();
        assert!(title.starts_with("7 errors in "));
        assert!(title.ends_with(".ideavimrc") && !title.contains('~'));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1], "line 2: E492: Not an editor command: x2");
        assert_eq!(lines[2], "and 5 more");
    }

    #[test]
    fn a_state_of_an_unknown_format_is_never_written_over() {
        let dir = std::env::temp_dir().join(format!("weep-vim-kept-{}", std::process::id()));
        let path = dir.join(STATE_FILE);
        std::fs::create_dir_all(&dir).unwrap();
        // What `restore` and `save` do with a file, by an engine's words.
        let run = |engine: &dyn Fn(&str) -> bool| {
            let mut kept = Kept::default();
            let text = kept.read(&path).unwrap();
            let taken = text.is_none_or(|t| engine(&t));
            kept.known(&path, taken, "old".into());
            if kept.restored() {
                kept.write(&path, "new".into(), "a test's");
            }
            std::fs::read_to_string(&path).unwrap()
        };
        let vim = |t: &str| Vim::new().restore(t);
        let helix = |t: &str| weep_helix::Helix::new().restore(t);
        for (engine, own, newer) in [
            (
                &vim as &dyn Fn(&str) -> bool,
                "weep-vim 1\n",
                "weep-vim 2\nreg a c x\n",
            ),
            (&helix, "weep-helix 1\n", "weep-helix 2\nreg a x\n"),
        ] {
            std::fs::write(&path, newer).unwrap();
            assert_eq!(run(engine), newer);
            std::fs::write(&path, own).unwrap();
            assert_eq!(run(engine), "new");
            std::fs::write(&path, own.replace('\n', "\r\n")).unwrap();
            assert_eq!(run(engine), "new");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_state_is_written_when_it_changed() {
        assert!(should_save(None, ""));
        assert!(should_save(Some("a"), "b"));
        assert!(!should_save(Some("a"), "a"));
        let t = Instant::now();
        assert!(!save_due(t, t + Duration::from_secs(59)));
        assert!(save_due(t, t + SAVE_EVERY));
        // A clock read before `last` is no minute passed.
        assert!(!save_due(t + SAVE_EVERY, t));
        let dir = std::env::temp_dir().join(format!("weep-vim-rc-{}", std::process::id()));
        let path = dir.join("nested").join(STATE_FILE);
        assert!(save_to(&path, None, "v1\n").unwrap());
        assert!(!save_to(&path, Some("v1\n"), "v1\n").unwrap());
        assert!(save_to(&path, Some("v1\n"), "v2\n").unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "v2\n");
        // Replaced whole: no temporary file is left beside it.
        let names = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(names, 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
