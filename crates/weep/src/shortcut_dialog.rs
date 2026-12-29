//! The Keymap tab's shortcut dialog (`docs/fleet-probe.md`, "Settings menu
//! and Keymap"): "Add Shortcut" or "Replace Shortcut", 416 wide at the
//! Goto popup's top, the line "Select shortcut for 'Debug | Step Into':", a
//! field that records the keys pressed ("Press key combination" while
//! empty), a line naming the actions the shortcut may conflict with, and
//! Cancel and Save, Save disabled while nothing is recorded. Every key is
//! recorded, Escape and Enter too, so the buttons are clicked; strokes
//! pressed within 0.3 s of each other make one sequence ("Ctrl+K
//! Ctrl+S"), a later one starts again. A conflict does not keep Save from
//! saving.

use crate::dialog::{button, ButtonKind};
use crate::keymap::presentable;
use crate::keymap_view::Row;
use crate::theme::{Metrics, Theme};
use gpui::{
    deferred, div, point, prelude::*, px, App, BoxShadow, Context, EventEmitter, FocusHandle,
    Focusable, KeystrokeEvent, SharedString, Subscription, Window,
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
    /// The strokes recorded, in Fleet's spelling.
    strokes: Vec<String>,
    last_stroke: Option<Instant>,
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
                let _ = this.update(cx, |d, cx| d.pressed(&keystroke, cx));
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
            strokes: Vec::new(),
            last_stroke: None,
            focus_handle,
            _intercept: intercept,
        }
    }

    fn pressed(&mut self, keystroke: &str, cx: &mut Context<Self>) {
        let stroke = weep_keymap::chord_from_gpui(keystroke, Platform::current());
        let now = Instant::now();
        let joined = self
            .last_stroke
            .is_some_and(|t| now.duration_since(t) < SEQUENCE_GAP);
        if !joined {
            self.strokes.clear();
        }
        self.strokes.push(stroke);
        self.last_stroke = Some(now);
        cx.notify();
    }

    fn chord(&self) -> Option<String> {
        (!self.strokes.is_empty()).then(|| self.strokes.join(" "))
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if let Some(chord) = self.chord() {
            cx.emit(ShortcutEvent::Save(chord));
        }
    }
}

impl Render for ShortcutDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let tui = crate::skin::Skin::current(cx) == crate::skin::Skin::Tui;
        let chord = self.chord();
        let conflict = chord.as_deref().and_then(|c| {
            conflict_line(&conflicts(&self.rows, c, self.action, Platform::current()))
        });
        let focused = self.focus_handle.is_focused(window);
        let save = cx.entity();
        let cancel = cx.entity();
        let refocus = self.focus_handle.clone();
        let recorded: SharedString = match &chord {
            Some(c) => presentable(c).into(),
            None => "Press key combination".into(),
        };
        let save_button = button(
            "shortcut-save",
            "Save".into(),
            ButtonKind::Primary,
            false,
            &theme,
            &m,
        )
        .px(px(m.dialog_button_pad_x))
        .min_w(px(m.dialog_button_min_width))
        .when(chord.is_none(), |b| b.opacity(0.5).cursor_default())
        .on_click(move |_, _, cx| save.update(cx, |this, cx| this.save(cx)));
        let cancel_button = button(
            "shortcut-cancel",
            "Cancel".into(),
            ButtonKind::Secondary,
            false,
            &theme,
            &m,
        )
        .px(px(m.dialog_button_pad_x))
        .min_w(px(m.dialog_button_min_width))
        .on_click(move |_, _, cx| cancel.update(cx, |_, cx| cx.emit(ShortcutEvent::Cancel)));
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
                .pt(px(m.dialog_top))
                .map(|d| theme.ui_text(d))
                .text_color(theme.popup_text)
                .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                    refocus.focus(window, cx)
                })
                .child(
                    div()
                        .w(px(m.shortcut_dialog_width))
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
                                .h(px(m.dialog_title_line))
                                .flex()
                                .items_center()
                                .text_size(px(m.dialog_title_font))
                                .child(self.title.clone()),
                        )
                        .child(
                            div()
                                .mt(px(m.dialog_title_gap))
                                .line_height(px(m.dialog_message_line))
                                .child(format!("Select shortcut for '{}':", self.action_title)),
                        )
                        .child(
                            div()
                                .mt(px(m.dialog_title_gap))
                                .h(px(m.settings_field_height))
                                .px(px(m.settings_control_pad_x))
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
                                .child(recorded),
                        )
                        .children(conflict.map(|line| {
                            div()
                                .mt(px(m.dialog_title_gap))
                                .text_color(theme.text_secondary)
                                .child(line)
                        }))
                        .child(
                            div()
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
