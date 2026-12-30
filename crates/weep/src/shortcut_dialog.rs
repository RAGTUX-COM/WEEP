//! Add or replace a shortcut. The keyboard button includes dialog keys
//! in a sequence. See `docs/fleet-probe.md`, “Settings menu and Keymap”.

use crate::dialog::{button, ButtonKind};
use crate::keymap::presentable;
use crate::keymap_view::Row;
use crate::theme::{Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::{
    deferred, div, point, prelude::*, px, App, BoxShadow, Context, EventEmitter, FocusHandle,
    Focusable, KeystrokeEvent, ScrollHandle, SharedString, Subscription, Window,
};
use std::time::{Duration, Instant};
use weep_keymap::Platform;

/// Strokes closer than this make one sequence (the probe: 0.3 s joined,
/// 0.5 s did not; an estimate between them).
const SEQUENCE_GAP: Duration = Duration::from_millis(400);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShortcutEvent {
    /// The shortcut in Fleet's spelling.
    Save(String),
    Cancel,
}

pub struct ShortcutDialog {
    title: SharedString,
    action_title: String,
    action: &'static str,
    /// Every action's chords, for the conflict line.
    rows: Vec<Row>,
    recorder: Recorder,
    scroll: ScrollHandle,
    focus_handle: FocusHandle,
    _intercept: Subscription,
}

impl EventEmitter<ShortcutEvent> for ShortcutDialog {}

impl Focusable for ShortcutDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// The titles of the rows other than `except` bound to `chord`, or to a
/// sequence `chord` starts, or that start it.
pub fn conflicts(rows: &[Row], chord: &str, except: &str, platform: Platform) -> Vec<String> {
    rows.iter()
        .filter(|r| r.id != except)
        .filter(|r| {
            r.chords.iter().any(|c| {
                c.split_whitespace()
                    .zip(chord.split_whitespace())
                    .all(|(a, b)| weep_keymap::same_chord(a, b, platform))
            })
        })
        .map(|r| r.title.clone())
        .collect()
}

/// The conflict line's words.
fn conflict_line(titles: &[String]) -> Option<String> {
    match titles {
        [] => None,
        [one] => Some(format!("This shortcut may conflict with '{one}'")),
        many => Some(format!(
            "This shortcut may conflict with {}",
            many.iter()
                .map(|t| format!("'{t}'"))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// Keys that only modify another.
fn is_modifier(key: &str) -> bool {
    matches!(
        key,
        "shift" | "control" | "alt" | "platform" | "function" | "fn" | "capslock"
    )
}

impl ShortcutDialog {
    pub fn new(
        replacing: bool,
        action: &'static str,
        rows: Vec<Row>,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let this = cx.weak_entity();
        let focus = focus_handle.clone();
        let intercept = cx.intercept_keystrokes(
            move |event: &KeystrokeEvent, window: &mut Window, cx: &mut App| {
                if !focus.contains_focused(window, cx) || is_modifier(&event.keystroke.key) {
                    return;
                }
                let os = if cfg!(target_os = "macos") {
                    gpui::OperatingSystem::Mac
                } else if cfg!(windows) {
                    gpui::OperatingSystem::Windows
                } else {
                    gpui::OperatingSystem::Linux
                };
                let keystroke = event.keystroke.unparse(os);
                cx.stop_propagation();
                let _ = this.update(cx, |d, cx| d.pressed(&keystroke, window, cx));
            },
        );
        ShortcutDialog {
            title: if replacing {
                "Replace Shortcut"
            } else {
                "Add Shortcut"
            }
            .into(),
            action_title: crate::keymap_view::title(action),
            action,
            rows,
            recorder: Recorder::default(),
            scroll: ScrollHandle::new(),
            focus_handle,
            _intercept: intercept,
        }
    }

    fn pressed(&mut self, keystroke: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.recorder.at.records() {
            let direction = match keystroke {
                "pageup" => Some(crate::list::Move::PageUp),
                "pagedown" => Some(crate::list::Move::PageDown),
                _ => None,
            };
            if let Some(direction) = direction {
                let line = cx.global::<Metrics>().dialog_message_line;
                crate::list::scroll_handle(self.scroll.clone(), line)(direction, window, cx);
                return;
            }
        }
        if let Some(event) = self.recorder.press(keystroke, Instant::now()) {
            cx.emit(event);
        } else {
            if self.recorder.at == Stop::Field {
                self.scroll.set_offset(point(px(0.), px(0.)));
            }
            cx.notify();
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stop {
    #[default]
    Field,
    Keyboard,
    NextKey,
    Cancel,
    Save,
}

impl Stop {
    fn records(self) -> bool {
        matches!(self, Self::Field | Self::NextKey)
    }

    fn step(self, forward: bool, can_save: bool) -> Self {
        use Stop::*;
        match (self, forward) {
            (Field | NextKey, true) | (Cancel, false) => Keyboard,
            (Keyboard, true) | (Save, false) => Cancel,
            (Field | NextKey, false) | (Cancel, true) if can_save => Save,
            (Field | NextKey, false) => Cancel,
            _ => Field,
        }
    }
}

#[derive(Default)]
struct Recorder {
    at: Stop,
    strokes: Vec<String>,
    last_stroke: Option<Instant>,
}

impl Recorder {
    fn chord(&self) -> Option<String> {
        (!self.strokes.is_empty()).then(|| self.strokes.join(" "))
    }

    fn press(&mut self, key: &str, now: Instant) -> Option<ShortcutEvent> {
        use Stop::*;
        let button = !self.at.records();
        match key {
            "escape" if self.at != NextKey => return Some(ShortcutEvent::Cancel),
            "tab" | "shift-tab" if self.at != NextKey => {
                self.at = self.at.step(key == "tab", !self.strokes.is_empty());
            }
            "left" | "right" if button => {
                self.at = self.at.step(key == "right", !self.strokes.is_empty());
            }
            "enter" | "space" if button || (key == "enter" && self.at == Field) => match self.at {
                Keyboard => self.at = NextKey,
                Cancel => return Some(ShortcutEvent::Cancel),
                _ => return self.chord().map(ShortcutEvent::Save),
            },
            _ => {
                if self.at != NextKey
                    && self
                        .last_stroke
                        .is_none_or(|t| now.duration_since(t) >= SEQUENCE_GAP)
                {
                    self.strokes.clear();
                }
                self.strokes
                    .push(weep_keymap::chord_from_gpui(key, Platform::current()));
                self.last_stroke = Some(now);
                self.at = Field;
            }
        }
        None
    }
}

fn dialog_top(height: f32, m: &Metrics) -> f32 {
    let content = 2. * (m.dialog_pad + 1.)
        + m.dialog_title_line
        + 3. * (m.dialog_title_gap + m.dialog_message_line)
        + m.settings_field_height
        + m.dialog_buttons_gap
        + m.button_height;
    (height - content - m.island_margin).clamp(m.island_margin, m.dialog_top)
}

impl ShortcutDialog {
    fn keyboard_button(
        &self,
        theme: &Theme,
        m: &Metrics,
        tui: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let armed = self.recorder.at == Stop::NextKey;
        let button = div()
            .id("shortcut-keyboard")
            .flex_shrink_0()
            .size(px(m.button_height))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .rounded(px(m.button_radius))
            .when(armed, |b| b.bg(theme.list_bg_focused))
            .hover(|style| style.bg(theme.list_bg_hovered))
            .tooltip(Tooltip::text(if armed {
                "Cancel recording the next key"
            } else {
                "Record any key, including Tab, Enter or Escape"
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.recorder.at = if this.recorder.at == Stop::NextKey {
                    Stop::Field
                } else {
                    Stop::NextKey
                };
                cx.notify();
            }))
            .child(if tui {
                div().child("⌨").into_any_element()
            } else {
                crate::assets::icon("weep/keyboard", m.icon_size, theme.icon_primary)
                    .into_any_element()
            });
        crate::focus_cycle::ring(
            button,
            self.recorder.at == Stop::Keyboard,
            m.button_radius,
            theme,
            m,
        )
    }
}

impl Render for ShortcutDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>().clone();
        let m = Metrics::for_window(window, cx);
        let viewport = window.viewport_size();
        let top = px(dialog_top(viewport.height.into(), &m));
        let margin = px(m.island_margin);
        let width = px(m.shortcut_dialog_width).min((viewport.width - margin * 2.).max(px(0.)));
        let height = (viewport.height - top - margin).max(px(0.));
        let tui = crate::skin::Skin::current(cx) == crate::skin::Skin::Tui;
        let chord = self.recorder.chord();
        let conflict = chord.as_deref().and_then(|c| {
            conflict_line(&conflicts(&self.rows, c, self.action, Platform::current()))
        });
        let at = self.recorder.at;
        let focused = at.records() && self.focus_handle.is_focused(window);

        let refocus = self.focus_handle.clone();
        let prompt = format!("Select shortcut for '{}':", self.action_title);
        let recorded: SharedString = match &chord {
            Some(c) if at == Stop::NextKey => format!("{} …", presentable(c)).into(),
            Some(c) => presentable(c).into(),
            None if at == Stop::NextKey => "Press any key".into(),
            None => "Press key combination".into(),
        };
        let save_button = button(
            "shortcut-save",
            "Save".into(),
            ButtonKind::Primary,
            at == Stop::Save,
            &theme,
            &m,
        )
        .px(px(m.dialog_button_pad_x))
        .min_w(px(m.dialog_button_min_width))
        .when(chord.is_none(), |b| b.opacity(0.5).cursor_default())
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(chord) = this.recorder.chord() {
                cx.emit(ShortcutEvent::Save(chord));
            }
        }));
        let cancel_button = button(
            "shortcut-cancel",
            "Cancel".into(),
            ButtonKind::Secondary,
            at == Stop::Cancel,
            &theme,
            &m,
        )
        .px(px(m.dialog_button_pad_x))
        .min_w(px(m.dialog_button_min_width))
        .on_click(cx.listener(|_, _, _, cx| cx.emit(ShortcutEvent::Cancel)));
        deferred(
            div()
                .id("shortcut-dialog")
                .track_focus(&self.focus_handle)
                .occlude()
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(top)
                .map(|d| theme.ui_text(d))
                .text_color(theme.popup_text)
                .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                    refocus.focus(window, cx)
                })
                .child(
                    div()
                        .w(width)
                        .max_h(height)
                        .p(px(m.dialog_pad))
                        .flex()
                        .flex_col()
                        .when(!tui, |d| d.rounded(px(m.dialog_radius)))
                        .border_1()
                        .border_color(theme.popup_border)
                        .bg(theme.popup_bg)
                        .shadow(vec![BoxShadow {
                            color: theme.shadow_medium,
                            offset: point(px(0.), px(m.popup_shadow_offset_y)),
                            blur_radius: px(m.popup_shadow_blur),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                        .child(
                            div()
                                .flex_shrink_0()
                                .h(px(m.dialog_title_line))
                                .flex()
                                .items_center()
                                .text_size(px(m.dialog_title_font))
                                .child(self.title.clone()),
                        )
                        .child(
                            div()
                                .mt(px(m.dialog_title_gap))
                                .id("shortcut-prompt")
                                .flex_shrink_0()
                                .line_height(px(m.dialog_message_line))
                                .overflow_hidden()
                                .tooltip(Tooltip::text(prompt.clone()))
                                .child(crate::label::fitted(prompt).middle()),
                        )
                        .child(
                            div()
                                .mt(px(m.dialog_title_gap))
                                .flex_shrink_0()
                                .h(px(m.settings_field_height))
                                .pl(px(m.settings_control_pad_x))
                                .pr(px((m.settings_field_height - m.button_height) / 2.))
                                .gap(px(m.settings_control_pad_x))
                                .flex()
                                .items_center()
                                .when(!tui, |d| d.rounded(px(m.input_radius)))
                                .bg(theme.input_bg)
                                .border_1()
                                .border_color(if focused {
                                    theme.border_focused
                                } else {
                                    theme.input_border
                                })
                                .text_color(if chord.is_some() {
                                    theme.text_primary
                                } else {
                                    theme.text_tertiary
                                })
                                .child(
                                    div()
                                        .id("shortcut-value")
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .tooltip(Tooltip::text(recorded.clone()))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.recorder.at = Stop::Field;
                                            cx.notify();
                                        }))
                                        .child(crate::label::fitted(recorded).middle()),
                                )
                                .child(self.keyboard_button(&theme, &m, tui, cx)),
                        )
                        .children(conflict.map(|line| {
                            let list = crate::label::wrapped(line, None)
                                .id("shortcut-conflicts")
                                .pr(px(m.menu_scrollbar_inset + m.menu_scrollbar_thumb))
                                .line_height(px(m.dialog_message_line))
                                .text_color(theme.text_secondary);
                            crate::scrollbar::scrolling_list(list, &self.scroll)
                                .mt(px(m.dialog_title_gap))
                                .child(crate::scrollbar::menu_scrollbar(
                                    "shortcut-scroll",
                                    &self.scroll,
                                    &theme,
                                    &m,
                                ))
                        }))
                        .child(
                            div()
                                .flex_shrink_0()
                                .mt(px(m.dialog_buttons_gap))
                                .flex()
                                .justify_end()
                                .gap(px(m.dialog_button_gap))
                                .child(cancel_button)
                                .child(save_button),
                        ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_skips_a_disabled_save_and_escape_cancels_from_every_button() {
        let now = Instant::now();
        let mut r = Recorder::default();
        assert_eq!(r.press("enter", now), None);
        for at in [Stop::Keyboard, Stop::Cancel, Stop::Field] {
            r.press("tab", now);
            assert_eq!(r.at, at);
            assert_eq!(r.press("escape", now), Some(ShortcutEvent::Cancel));
        }
        assert_eq!(r.chord(), None);
        r.press("f7", now);
        r.press("shift-tab", now);
        assert_eq!(r.at, Stop::Save);
        assert_eq!(r.press("escape", now), Some(ShortcutEvent::Cancel));
        assert_eq!(
            r.press("space", now),
            Some(ShortcutEvent::Save("f7".into()))
        );
        r.press("left", now);
        assert_eq!(r.press("enter", now), Some(ShortcutEvent::Cancel));
    }

    #[test]
    fn the_keyboard_button_accepts_one_dialog_key_even_after_a_pause() {
        let now = Instant::now();
        for (key, name) in [
            ("escape", "escape"),
            ("enter", "return"),
            ("tab", "tab"),
            ("shift-tab", "shift-tab"),
        ] {
            let mut r = Recorder::default();
            r.press("f8", now);
            r.press("tab", now);
            r.press("space", now);
            let later = now + Duration::from_secs(2);
            assert_eq!(r.press(key, later), None);
            assert_eq!(
                r.press("enter", later),
                Some(ShortcutEvent::Save(format!("f8 {name}")))
            );
        }
    }

    #[test]
    fn ordinary_sequences_expire_and_modified_dialog_keys_still_record() {
        let now = Instant::now();
        let mut r = Recorder::default();
        r.press("space", now);
        r.press("shift-enter", now + Duration::from_millis(300));
        assert_eq!(r.chord().as_deref(), Some("space shift-return"));
        r.press("left", now + Duration::from_millis(800));
        assert_eq!(r.chord().as_deref(), Some("left"));
    }

    fn row(id: &'static str, title: &str, chords: &[&str]) -> Row {
        Row {
            id,
            title: title.into(),
            chords: chords.iter().map(|c| c.to_string()).collect(),
        }
    }

    #[test]
    fn shortcut_sequences_can_share_a_prefix() {
        let rows = vec![
            row("first", "First", &["ctrl-k"]),
            row("second", "Second", &["ctrl-k ctrl-b"]),
            row("third", "Third", &["ctrl-k ctrl-s return"]),
        ];
        let os = Platform::Windows;
        assert_eq!(
            conflicts(&rows, "ctrl-k ctrl-s", "new", os),
            ["First", "Third"]
        );
        assert_eq!(
            conflicts(&rows, "ctrl-k ctrl-s numpadenter", "new", os),
            ["First", "Third"]
        );
    }

    #[test]
    fn conflicts_name_the_other_actions_on_the_chord() {
        let rows = vec![
            row("copy", "Copy", &["ctrl-c", "ctrl-insert"]),
            row("cut", "Cut", &["ctrl-x"]),
            row("git/blame", "Git | Toggle Blame", &["ctrl-k ctrl-b"]),
            row("paste", "Paste", &["ctrl-v"]),
        ];
        let l = Platform::Linux;
        assert_eq!(conflicts(&rows, "ctrl-c", "paste", l), ["Copy"]);
        assert!(conflicts(&rows, "ctrl-c", "copy", l).is_empty());
        assert!(conflicts(&rows, "ctrl-q", "paste", l).is_empty());
        // A sequence's first stroke.
        assert_eq!(
            conflicts(&rows, "ctrl-k", "paste", l),
            ["Git | Toggle Blame"]
        );
        assert_eq!(
            conflict_line(&["Copy".into(), "Cut".into()]).unwrap(),
            "This shortcut may conflict with 'Copy', 'Cut'"
        );
        assert_eq!(
            conflict_line(&["Copy".into()]).unwrap(),
            "This shortcut may conflict with 'Copy'"
        );
    }
}
