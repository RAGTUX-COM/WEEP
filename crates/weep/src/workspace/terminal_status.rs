//! What a terminal's program says it is doing (M13, OSC 7501,
//! `weep_terminal::status`), on its tab and, with
//! `weep.terminal.statusNotifications`, as a system notification while no
//! window of WEEP's is active. WEEP's own: Fleet's terminal tab says nothing
//! of its program. The marks are the run tab's (M8), so they stand still and
//! cost no frames.

use super::*;
use crate::terminal::TerminalView;
use gpui::WindowId;
use std::time::{Duration, Instant};
use weep_terminal::status::{plain, Kind, Record, State};

/// No terminal notifies again before this, unless what it says is more
/// pressing (estimate).
const NOTIFY_AGAIN: Duration = Duration::from_secs(5);
/// A program's message is cut after this many characters (estimate).
const MESSAGE_CHARS: usize = 120;
/// Before a notification's tag: the window and the terminal follow.
const TAG: &str = "weep-terminal";

/// Whether notifications go to an XDG desktop's server.
const XDG: bool = cfg!(any(target_os = "linux", target_os = "freebsd"));

/// What a tab shows of its program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    /// With its progress in percent where the program tells it.
    Working(Option<u8>),
    Blocked,
    Error,
    Done,
}

impl Mark {
    fn of(record: &Record) -> Option<Mark> {
        match record.state {
            State::Idle => None,
            State::Working => Some(Mark::Working(record.progress)),
            State::Blocked => Some(Mark::Blocked),
            State::Error => Some(Mark::Error),
            State::Done => Some(Mark::Done),
        }
    }

    /// The tui skin's glyph and its colour.
    pub(super) fn glyph(self, theme: &Theme) -> (&'static str, gpui::Hsla) {
        match self {
            Mark::Working(_) => ("▶", theme.text_positive),
            Mark::Blocked => ("?", theme.icon_yellow),
            Mark::Error => ("!", theme.text_dangerous),
            Mark::Done => ("✓", theme.text_positive),
        }
    }

    /// The mark in the bottom right corner of a tab's icon, as a run tab's.
    pub(super) fn badge(self, theme: &Theme, m: &Metrics) -> Div {
        let corner = || div().absolute().right_0().bottom_0();
        let dot = |size: f32, color| corner().size(px(size)).rounded_full().bg(color);
        match self {
            // A bar as wide as the icon, filled as far as it got.
            Mark::Working(Some(percent)) => {
                let height = px(m.run_tab_running_dot / 2.);
                corner()
                    .left_0()
                    .h(height)
                    .rounded_full()
                    .bg(theme.text_tertiary)
                    .child(
                        div()
                            .h(height)
                            .w(px(m.icon_size * f32::from(percent.min(100)) / 100.))
                            .rounded_full()
                            .bg(theme.icon_green),
                    )
            }
            Mark::Working(None) => dot(m.run_tab_running_dot, theme.icon_green),
            Mark::Blocked => dot(m.run_tab_badge, theme.icon_yellow),
            Mark::Done => dot(m.run_tab_running_dot, theme.icon_blue),
            Mark::Error => failed_badge(theme, m),
        }
    }
}

/// The red disc with its "!" in the island's colour (batch 13), of a failed
/// run and of a program that reports an error.
pub(super) fn failed_badge(theme: &Theme, m: &Metrics) -> Div {
    let bar = m.run_tab_badge / 7.;
    div()
        .absolute()
        .right_0()
        .bottom_0()
        .size(px(m.run_tab_badge))
        .rounded_full()
        .bg(theme.icon_red)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(bar * 0.75))
        .child(
            div()
                .w(px(bar))
                .h(px(bar * 2.5))
                .bg(theme.island_background),
        )
        .child(div().size(px(bar)).bg(theme.island_background))
}

/// A record in words, for a tooltip or a notification: one line of plain
/// text. None for a program that has nothing to do.
fn words(record: &Record, app: Option<&str>) -> Option<String> {
    let said = match (record.state, record.kind) {
        (State::Idle, _) => return None,
        (State::Working, _) => match record.progress {
            Some(percent) => format!("working, {percent} %"),
            None => "working".to_string(),
        },
        (State::Blocked, Some(Kind::Permission)) => "waiting for your permission".to_string(),
        (State::Blocked, Some(Kind::Question)) => "waiting for your answer".to_string(),
        (State::Blocked, Some(Kind::Auth)) => "waiting for you to sign in".to_string(),
        (State::Blocked, None) => "waiting for you".to_string(),
        (State::Error, _) => "stopped by an error".to_string(),
        (State::Done, _) => "done".to_string(),
    };
    let line = |text: &str| {
        let text = plain(text);
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        match text.char_indices().nth(MESSAGE_CHARS) {
            Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
            None => text,
        }
    };
    let app = app.map(line).filter(|t| !t.is_empty());
    let more = record.msg.as_deref().or(record.title.as_deref());
    let more = more.map(line).filter(|t| !t.is_empty());
    let mut words = match app {
        Some(app) => format!("{app}: {said}"),
        None => {
            let mut chars = said.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    };
    if let Some(more) = more {
        words = format!("{words} ({more})");
    }
    Some(words)
}

/// `body` as a system notification takes it. On the XDG desktops a server
/// may read a body as markup (its `body-markup`), so a program's `<a href=…>`
/// would be a link in WEEP's name; macOS and Windows show the text itself.
fn notification_body(body: String, markup: bool) -> String {
    if !markup {
        return body;
    }
    body.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Whether a terminal that said `before` and says `now` is worth a
/// notification, `last` being the one it sent before and how long ago.
fn notifies(before: Option<State>, now: Option<State>, last: Option<(State, Duration)>) -> bool {
    let Some(now) = now.filter(|_| before != now) else {
        return false;
    };
    matches!(now, State::Blocked | State::Error | State::Done)
        && last.is_none_or(|(sent, ago)| ago >= NOTIFY_AGAIN || now > sent)
}

fn tag(window: WindowId, terminal: usize) -> String {
    format!("{TAG}-{}-{terminal}", window.as_u64())
}

/// The window and the terminal of a notification's tag.
fn from_tag(tag: &str) -> Option<(u64, usize)> {
    let (window, terminal) = tag.strip_prefix(TAG)?.strip_prefix('-')?.split_once('-')?;
    Some((window.parse().ok()?, terminal.parse().ok()?))
}

impl Workspace {
    /// The mark of a terminal's tab (`weep.terminal.programStatus`).
    pub(super) fn terminal_mark(&self, tab: ToolTab, cx: &App) -> Option<Mark> {
        if tab.tool != Tool::Terminal || !Self::settings(cx).weep_terminal_program_status() {
            return None;
        }
        Mark::of(self.terminal_view(tab.instance)?.read(cx).status()?)
    }

    /// What its program says, for the tab's tooltip.
    pub(super) fn terminal_words(&self, tab: ToolTab, cx: &App) -> Option<String> {
        if tab.tool != Tool::Terminal || !Self::settings(cx).weep_terminal_program_status() {
            return None;
        }
        let view = self.terminal_view(tab.instance)?.read(cx);
        words(view.status()?, view.status_app())
    }

    /// A terminal's program said something else than `before`.
    pub(super) fn terminal_status_changed(
        &mut self,
        view: &Entity<TerminalView>,
        before: Option<State>,
        cx: &mut Context<Self>,
    ) {
        // A closed one that can still be reopened says nothing.
        let Some(id) = self.terminals.iter().find(|(_, v)| v == view).map(|t| t.0) else {
            return;
        };
        cx.notify();
        let settings = Self::settings(cx);
        if !settings.weep_terminal_program_status()
            || !settings.weep_terminal_status_notifications()
            || cx.active_window().is_some()
        {
            return;
        }
        let shown = view.read(cx);
        let now = shown.status().map(|r| r.state);
        let last = self
            .status_notified
            .get(&id)
            .map(|(state, at)| (*state, at.elapsed()));
        if !notifies(before, now, last) {
            return;
        }
        let (Some(state), Some(body)) = (
            now,
            shown.status().and_then(|r| words(r, shown.status_app())),
        ) else {
            return;
        };
        self.status_notified.insert(id, (state, Instant::now()));
        let workspace = self
            .root
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| display_path(&self.root));
        let title = format!("{workspace}: {}", shown.title());
        // Set with the first notification: before one, nothing is asked of
        // the system.
        cx.on_system_notification_response(|response, cx| {
            if let Some((window, terminal)) = from_tag(&response.tag) {
                closing::show_terminal(window, terminal, cx);
            }
        });
        cx.show_system_notification(gpui::SystemNotification {
            tag: tag(self.window.window_id(), id).into(),
            title: title.into(),
            body: notification_body(body, XDG).into(),
            actions: Vec::new(),
        });
    }

    /// Brings a terminal forward, wherever its tab is, and gives it the
    /// focus.
    pub(super) fn show_terminal(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let this = |t: &ToolTab| t.tool == Tool::Terminal && t.instance == id;
        if let Some((p, ix)) = self.hosted_tool(this) {
            self.activate_tab(p, ix, window, cx);
            return;
        }
        for side in Side::ALL {
            let panel = self.panel_mut(side);
            if let Some(ix) = panel.seek(this) {
                panel.active = ix;
                panel.open = true;
                self.focus_tool_tab(side, ix, window, cx);
                self.save_layout();
                cx.notify();
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(state: State) -> Record {
        Record {
            state,
            kind: None,
            progress: None,
            app: None,
            title: None,
            msg: None,
        }
    }

    #[test]
    fn a_mark_for_all_but_idle() {
        assert_eq!(Mark::of(&record(State::Idle)), None);
        assert_eq!(Mark::of(&record(State::Blocked)), Some(Mark::Blocked));
        let half = Record {
            progress: Some(50),
            ..record(State::Working)
        };
        assert_eq!(Mark::of(&half), Some(Mark::Working(Some(50))));
    }

    #[test]
    fn a_record_in_words() {
        let blocked = Record {
            kind: Some(Kind::Permission),
            msg: Some("trust  this\u{202e} folder".into()),
            ..record(State::Blocked)
        };
        assert_eq!(
            words(&blocked, Some("claude-code")).as_deref(),
            Some("claude-code: waiting for your permission (trust this folder)")
        );
        assert_eq!(words(&record(State::Done), None).as_deref(), Some("Done"));
        assert_eq!(words(&record(State::Idle), Some("x")), None);
        let long = Record {
            msg: Some("é".repeat(500)),
            ..record(State::Working)
        };
        let words = words(&long, None).unwrap();
        assert_eq!(words, format!("Working ({}…)", "é".repeat(MESSAGE_CHARS)));
    }

    #[test]
    fn a_programs_words_are_no_markup() {
        let blocked = Record {
            msg: Some(format!(
                "<a href=\"http://h\">Sign in</a> & {}",
                "<".repeat(200)
            )),
            ..record(State::Blocked)
        };
        let words = words(&blocked, None).unwrap();
        // Escaped after the cut: no entity is parted.
        let shown = notification_body(words.clone(), true);
        assert!(shown.starts_with(
            "Waiting for you (&lt;a href=\"http://h\"&gt;Sign in&lt;/a&gt; &amp; &lt;&lt;"
        ));
        assert!(!shown.contains(['<', '>']) && shown.ends_with("&lt;…)"));
        assert_eq!(notification_body(words.clone(), false), words);
    }

    #[test]
    fn what_is_worth_a_notification() {
        use State::*;
        let soon = Duration::from_secs(1);
        assert!(notifies(Some(Working), Some(Blocked), None));
        assert!(notifies(None, Some(Done), None));
        assert!(!notifies(None, Some(Working), None));
        assert!(!notifies(Some(Blocked), None, None));
        // The same state with another message.
        assert!(!notifies(Some(Blocked), Some(Blocked), None));
        // Soon after another: only what presses more.
        assert!(!notifies(Some(Working), Some(Done), Some((Blocked, soon))));
        assert!(notifies(Some(Working), Some(Blocked), Some((Done, soon))));
        let later = Some((Blocked, NOTIFY_AGAIN));
        assert!(notifies(Some(Working), Some(Done), later));
    }

    #[test]
    fn a_tag_names_its_terminal() {
        assert_eq!(
            from_tag("weep-terminal-4294967298-7"),
            Some((4294967298, 7))
        );
        assert_eq!(from_tag("weep-terminal-x-7"), None);
        assert_eq!(from_tag("other-1-7"), None);
    }
}
