//! Helix mode's `weep/helix/edit-config` and `weep/helix/reload-config`
//! are here too, the same two actions on its config (`crate::helix`).
//!
//! `weep/vim/edit-rc` and `weep/vim/reload-rc` (WEEP's own ids,
//! `docs/weep-ids.md`), and the notification of a vimrc's errors. Which
//! file, when it is sourced and the state between runs are
//! `crate::vim_rc`'s.

use super::*;
use crate::vim_rc::{self, Loaded, Notice};
use std::rc::Rc;

impl Workspace {
    /// The handlers, for the workspace's root element.
    pub(super) fn vim_rc_actions<E: InteractiveElement>(e: E, cx: &mut Context<Self>) -> E {
        e.on_action(cx.listener(|this, _: &EditVimRc, _, cx| this.edit_vim_rc(cx)))
            .on_action(cx.listener(|this, _: &ReloadVimRc, _, cx| this.reload_vim_rc(cx)))
            .on_action(cx.listener(|this, _: &EditHelixConfig, _, cx| this.edit_helix_config(cx)))
            .on_action(
                cx.listener(|this, _: &ReloadHelixConfig, _, cx| this.reload_helix_config(cx)),
            )
            .on_action(
                cx.listener(|this, _: &RestartLanguageServers, _, cx| this.restart_servers(cx)),
            )
    }

    /// `weep/helix/edit-config`: Helix mode's config in a tab, WEEP's own
    /// `helix.toml` made when there is none (Helix's own file is only
    /// read). Saving it reads it again (the settings' poll sees the change).
    pub(super) fn edit_helix_config(&mut self, cx: &mut Context<Self>) {
        let path = crate::helix::config_file_for_edit(cx);
        self.open_own_file(path, crate::helix::CONFIG_TEMPLATE, cx);
    }

    /// `weep/helix/reload-config`: the config read again now over the
    /// default keymaps; what came of it said here.
    fn reload_helix_config(&mut self, cx: &mut Context<Self>) {
        use crate::helix::Loaded as Read;
        let title = "Helix config file";
        match crate::helix::load(cx) {
            Read::Off => self.notify(
                Level::Info,
                title,
                Some("Helix mode is off: no file is read".into()),
                cx,
            ),
            Read::Missing => {
                let text = "No file to read: weep.helix.configFile, helix.toml in WEEP's \
                            config folder or Helix's own config.toml. Edit Helix Config File \
                            makes one."
                    .to_string();
                self.notify(Level::Info, title, Some(text), cx);
            }
            Read::Read { path, skipped: 0 } => self.notify(
                Level::Success,
                "Helix config file reloaded",
                Some(path.display().to_string()),
                cx,
            ),
            Read::Read { .. } => {
                if let Some(notice) = crate::helix::take_notice(cx) {
                    self.helix_notice(notice, cx);
                }
            }
        }
    }

    /// What a config's load passed over (or both modes being on), with the
    /// file's action as the link.
    pub fn helix_notice(&mut self, notice: Notice, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let edit: crate::notifications::LinkFn = Rc::new(move |_, cx| {
            let _ = weak.update(cx, |this, cx| this.edit_helix_config(cx));
        });
        self.notifications.update(cx, |n, cx| {
            n.push_linked(
                Level::Info,
                notice.title,
                Some(notice.text),
                ("Edit Helix Config File".into(), edit),
                cx,
            )
        });
    }

    /// `weep/vim/edit-rc`: the vimrc in a tab, an empty `vimrc` made in
    /// WEEP's config folder when there is none. Saving it sources it again
    /// (the settings' poll sees the change).
    pub(super) fn edit_vim_rc(&mut self, cx: &mut Context<Self>) {
        let path = vim_rc::rc_file_for_edit(cx);
        self.open_own_file(path, "", cx);
    }

    /// `weep/vim/reload-rc`: the vimrc sourced again now, its mappings
    /// cleared first; what came of it said here.
    fn reload_vim_rc(&mut self, cx: &mut Context<Self>) {
        let title = "Vim RC file";
        match vim_rc::load(cx) {
            Loaded::Off => self.notify(
                Level::Info,
                title,
                Some("Vim emulation is off: no file is read".into()),
                cx,
            ),
            Loaded::Missing => {
                let text = "No file to read: weep.vim.rcFile, vimrc in WEEP's config folder \
                            or ~/.ideavimrc. Edit Vim RC File makes one."
                    .to_string();
                self.notify(Level::Info, title, Some(text), cx);
            }
            Loaded::Sourced { path, errors: 0 } => self.notify(
                Level::Success,
                "Vim RC file reloaded",
                Some(path.display().to_string()),
                cx,
            ),
            Loaded::Sourced { .. } => {
                if let Some(notice) = vim_rc::take_notice(cx) {
                    self.vim_rc_notice(notice, cx);
                }
            }
        }
    }

    /// A load's errors: the file and the first lines, with the file's
    /// action as the link.
    pub fn vim_rc_notice(&mut self, notice: Notice, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let edit: crate::notifications::LinkFn = Rc::new(move |_, cx| {
            let _ = weak.update(cx, |this, cx| this.edit_vim_rc(cx));
        });
        self.notifications.update(cx, |n, cx| {
            n.push_linked(
                Level::Error,
                notice.title,
                Some(notice.text),
                ("Edit Vim RC File".into(), edit),
                cx,
            )
        });
    }
}
