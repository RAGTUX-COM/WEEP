//! Closing a terminal without losing what runs in it (M13): the question
//! before a busy one closes (`weep.terminal.confirmClose`), and
//! `tabs/reopen-closed-tab`, which gets it back with its program still
//! running for `weep.terminal.undoCloseSeconds`. WEEP's own: Fleet ends a
//! shell with its tab, asking nothing.

use super::*;
use crate::terminal::TerminalView;
use std::time::Duration;
use weep_terminal::Profile;

/// Where a tab was, for it to come back to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TabPlace {
    /// A panel's half by its id, and the place in its row.
    Half(Side, usize, usize),
    /// A split by its id, and the place in its row.
    Pane(usize, usize),
}

/// What `tabs/reopen-closed-tab` opens again.
pub(super) enum Closed {
    File(PathBuf),
    Terminal(ClosedTerminal),
}

impl Closed {
    pub(super) fn path(&self) -> Option<&PathBuf> {
        match self {
            Closed::File(path) => Some(path),
            Closed::Terminal(_) => None,
        }
    }

    pub(super) fn path_mut(&mut self) -> Option<&mut PathBuf> {
        match self {
            Closed::File(path) => Some(path),
            Closed::Terminal(_) => None,
        }
    }
}

pub(super) struct ClosedTerminal {
    id: usize,
    place: TabPlace,
    profile: Profile,
    folder: PathBuf,
    /// The terminal while its shell is kept, and the wait for its end.
    kept: Option<(Entity<TerminalView>, gpui::Task<()>)>,
}

/// Whether closing asks, under `weep.terminal.confirmClose`.
fn asks(policy: &str, busy: bool) -> bool {
    match policy {
        "never" => false,
        "always" => true,
        _ => busy,
    }
}

/// "a", "a and b", "a, b and c", each name once.
fn listed(names: &[String]) -> String {
    let mut once: Vec<&str> = Vec::new();
    for name in names {
        if !once.contains(&name.as_str()) {
            once.push(name);
        }
    }
    match once.as_slice() {
        [] => String::new(),
        [one] => one.to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// The sentence for the programs that closing would end.
pub(super) fn would_end(names: &[String]) -> String {
    match names {
        [one] => format!("{one} is running in a terminal and will be ended."),
        _ => format!(
            "{} terminals are in use and will be ended: {}.",
            names.len(),
            listed(names)
        ),
    }
}

/// `message`, with the programs that closing would end as well.
pub(super) fn with_running(message: String, names: &[String]) -> String {
    if names.is_empty() {
        message
    } else {
        format!("{message} {}", would_end(names))
    }
}

/// What the question about terminals' tabs says.
fn tabs_message(names: &[String], undo: u64) -> String {
    let running = match names {
        [one] => format!("{one} is running in it."),
        _ => format!("Running in them: {}.", listed(names)),
    };
    match undo {
        0 => running,
        1 => format!("{running} Reopen Closed Tab gets it back within 1 second."),
        _ => format!("{running} Reopen Closed Tab gets it back within {undo} seconds."),
    }
}

impl Workspace {
    /// The programs of the terminals that closing asks about: those of
    /// `only` or, for the window, every one, the closed ones still kept
    /// included.
    pub(super) fn terminals_running(&self, only: Option<&[usize]>, cx: &App) -> Vec<String> {
        let policy = Self::settings(cx).weep_terminal_confirm_close();
        let open = self.terminals.iter().map(|(id, view)| (*id, view));
        let kept = self.closed.iter().filter_map(|closed| match closed {
            Closed::Terminal(t) => Some((t.id, &t.kept.as_ref()?.0)),
            Closed::File(_) => None,
        });
        open.chain(kept)
            .filter(|(id, _)| only.is_none_or(|ids| ids.contains(id)))
            .map(|(_, view)| view.read(cx))
            .filter(|view| !view.ended() && asks(policy, view.busy()))
            .map(|view| view.program_name())
            .collect()
    }

    /// Asks about the busy ones among terminals about to close; `then` runs
    /// on yes. False where there is nothing to ask.
    pub(super) fn ask_about_terminals(
        &mut self,
        ids: &[usize],
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) -> bool {
        let names = self.terminals_running(Some(ids), cx);
        if names.is_empty() {
            return false;
        }
        let undo = Self::settings(cx).weep_terminal_undo_close_seconds();
        let (title, close) = match names.len() {
            1 => ("Close the terminal?".to_string(), "Close Terminal"),
            n => (format!("Close {n} terminals?"), "Close Terminals"),
        };
        self.confirm(
            title,
            Some(tabs_message(&names, undo).into()),
            vec![
                DialogButton::dangerous(close),
                DialogButton::secondary("Cancel"),
            ],
            cx,
            move |this, choice, cx| {
                if choice == 0 {
                    // Once this dialog has given the focus back.
                    let (entity, window) = (cx.entity(), this.window);
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, cx| {
                            entity.update(cx, |this, cx| then(this, window, cx))
                        });
                    });
                }
            },
        );
        true
    }

    /// Before a dialog takes the focus: the terminal that has it, to give
    /// it back to when the dialog is cancelled.
    pub(super) fn remember_terminal(&self, cx: &mut Context<Self>) {
        let (entity, window) = (cx.entity(), self.window);
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                entity.update(cx, |this, cx| {
                    let handles = this.terminals.iter().map(|(_, v)| v.focus_handle(cx));
                    let had = handles.into_iter().find(|h| h.is_focused(window));
                    // A dialog in another's place: the first one's.
                    if had.is_some() {
                        this.dialog_terminal = had;
                    }
                })
            });
        });
    }

    /// Asks before the window's terminals end with it (or with the app,
    /// `names` then every window's); `then` runs on yes.
    pub(super) fn ask_about_ending(
        &mut self,
        title: &str,
        button: &'static str,
        names: &[String],
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Workspace, &mut Context<Workspace>) + 'static,
    ) {
        self.confirm(
            title.into(),
            Some(would_end(names).into()),
            vec![
                DialogButton::dangerous(button),
                DialogButton::secondary("Cancel"),
            ],
            cx,
            move |_, choice, cx| {
                if choice == 0 {
                    let entity = cx.entity();
                    cx.defer(move |cx| entity.update(cx, |this, cx| then(this, cx)));
                }
            },
        );
    }

    /// A terminal's tab is gone from `place`: its shell is kept for a while,
    /// unless it ended by itself.
    pub(super) fn terminal_closed(&mut self, id: usize, place: TabPlace, cx: &mut Context<Self>) {
        self.status_notified.remove(&id);
        let Some(at) = self.terminals.iter().position(|(tid, _)| *tid == id) else {
            return;
        };
        let (_, view) = self.terminals.remove(at);
        let shown = view.read(cx);
        let once = shown.runs_once();
        if shown.ended() && !once {
            return;
        }
        let (profile, folder) = (shown.profile().clone(), shown.folder());
        let seconds = Self::settings(cx).weep_terminal_undo_close_seconds();
        if seconds == 0 && once {
            return;
        }
        let kept = (seconds > 0).then(|| {
            let wait = cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs(seconds))
                    .await;
                let _ = this.update(cx, |this, cx| this.end_kept_terminal(id, cx));
            });
            (view, wait)
        });
        self.closed.push(Closed::Terminal(ClosedTerminal {
            id,
            place,
            profile,
            folder,
            kept,
        }));
    }

    /// The time to get a closed terminal back as it was is over: its shell
    /// ends. A debuggee's terminal is forgotten, for a new one would start
    /// the program again.
    fn end_kept_terminal(&mut self, id: usize, cx: &mut Context<Self>) {
        self.closed.retain_mut(|closed| {
            let Closed::Terminal(terminal) = closed else {
                return true;
            };
            if terminal.id != id {
                return true;
            }
            let Some((view, wait)) = terminal.kept.take() else {
                return true;
            };
            // This runs in that very task.
            wait.detach();
            let view = view.read(cx);
            terminal.folder = view.folder();
            !view.runs_once()
        });
    }

    /// A kept terminal's shell ended by itself: there is nothing to get
    /// back.
    pub(super) fn kept_terminal_exited(&mut self, view: &Entity<TerminalView>) {
        self.closed.retain(|closed| match closed {
            Closed::Terminal(t) => t.kept.as_ref().is_none_or(|(kept, _)| kept != view),
            Closed::File(_) => true,
        });
    }

    /// `tabs/reopen-closed-tab` for a terminal: as it was while its shell is
    /// kept, else a new shell in the folder the old one was in.
    pub(super) fn reopen_terminal(
        &mut self,
        closed: ClosedTerminal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = match closed.kept {
            Some((view, _)) => {
                let forms = self.present.link_forms();
                view.update(cx, |v, _| v.set_link_forms(forms));
                self.terminals.push((closed.id, view));
                closed.id
            }
            None => {
                let folder = if closed.folder.is_dir() {
                    closed.folder
                } else {
                    self.root.clone()
                };
                self.open_shell(closed.profile, folder, window, cx)
            }
        };
        let tab = ToolTab {
            tool: Tool::Terminal,
            instance: id,
        };
        self.put_tool_back(tab, closed.place, window, cx);
        self.save_layout();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn when_closing_asks() {
        for (policy, busy, asked) in [
            ("never", true, false),
            ("automatic", true, true),
            ("automatic", false, false),
            ("always", false, true),
        ] {
            assert_eq!(asks(policy, busy), asked, "{policy} {busy}");
        }
    }

    #[test]
    fn what_the_question_says() {
        assert_eq!(
            tabs_message(&names(&["node"]), 60),
            "node is running in it. Reopen Closed Tab gets it back within 60 seconds."
        );
        assert_eq!(
            tabs_message(&names(&["node", "vim", "node"]), 0),
            "Running in them: node and vim."
        );
        assert_eq!(
            would_end(&names(&["claude-code"])),
            "claude-code is running in a terminal and will be ended."
        );
        assert_eq!(
            would_end(&names(&["a", "b", "c"])),
            "3 terminals are in use and will be ended: a, b and c."
        );
        assert_eq!(with_running("Unsaved.".into(), &[]), "Unsaved.");
        assert_eq!(
            with_running("Unsaved.".into(), &names(&["vim"])),
            "Unsaved. vim is running in a terminal and will be ended."
        );
    }
}
