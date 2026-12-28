//! Vim mode's keys: Fleet's `vimEmulationEnabled` (its Settings row
//! "Enable Vim emulation", General) and WEEP's own `weep.vim.*`, which take
//! the mode past the editor (lists, single-line fields), choose the Ctrl
//! chords it takes from the keymap, name the vimrc and keep the engine's
//! state between runs. They follow vim mode being the modal mode in use
//! (`helix.rs`: with WEEP's Helix mode on too, that one acts).

use crate::Settings;

impl Settings {
    /// `vimEmulationEnabled`: "Enable Vim emulation" ("Experimental version
    /// with limited features"). Default false (Fleet's page, the vim probe).
    pub fn vim_emulation_enabled(&self) -> bool {
        self.bool("vimEmulationEnabled").unwrap_or(false)
    }

    /// `weep.vim.lists` (WEEP's own): with vim mode on, j and k, gg and G,
    /// Ctrl+D and Ctrl+U and `/` move in every list (Fleet's j and k open
    /// a tree's speed search instead). Default true.
    pub fn weep_vim_lists(&self) -> bool {
        self.vim_acts() && self.bool("weep.vim.lists").unwrap_or(true)
    }

    /// `weep.vim.fields` (WEEP's own): with vim mode on, Escape in a
    /// single-line field (the find bar, Goto, the prompts) goes to normal
    /// mode, and a second Escape does what one did before. Default true.
    pub fn weep_vim_fields(&self) -> bool {
        self.vim_acts() && self.bool("weep.vim.fields").unwrap_or(true)
    }

    /// `weep.vim.ctrlKeys` (WEEP's own): the Ctrl chords vim mode takes from
    /// the keymap, as a string of their keys ("dufbeyorawx[" takes Ctrl+D,
    /// Ctrl+U, ...); None for the default, the chords Fleet's plugin takes
    /// (`weep_vim::FLEET_CTRL_CHORDS`). Upper case reads as lower case.
    pub fn weep_vim_ctrl_keys(&self) -> Option<Vec<char>> {
        let keys = self.str("weep.vim.ctrlKeys")?;
        let mut out: Vec<char> = Vec::new();
        for c in keys.chars().filter(|c| !c.is_whitespace()) {
            let c = c.to_ascii_lowercase();
            if !out.contains(&c) {
                out.push(c);
            }
        }
        Some(out)
    }

    /// `weep.vim.rcFile` (WEEP's own): the vimrc vim mode sources, as a path
    /// (`~` for the home folder; a relative one is in WEEP's config folder).
    /// None (the default, or an empty string) for WEEP's own `vimrc`, else
    /// `~/.ideavimrc` (the app's `vim_rc::rc_file`). Only while vim mode is on.
    pub fn weep_vim_rc_file(&self) -> Option<String> {
        if !self.vim_acts() {
            return None;
        }
        let path = self.str("weep.vim.rcFile")?.trim();
        (!path.is_empty()).then(|| path.to_string())
    }

    /// `weep.vim.persistState` (WEEP's own): with vim mode on, the engine's
    /// registers, file marks, histories, last search and substitute are kept
    /// in `vim-state` in WEEP's config folder between runs (Vim's viminfo).
    /// Default true.
    pub fn weep_vim_persist_state(&self) -> bool {
        self.vim_acts() && self.bool("weep.vim.persistState").unwrap_or(true)
    }
}

#[cfg(test)]
mod tests {
    use crate::Settings;

    #[test]
    fn off_by_default_and_the_rest_follow_it() {
        let s = Settings::parse("{}").unwrap();
        assert!(!s.vim_emulation_enabled());
        assert!(!s.weep_vim_lists());
        assert!(!s.weep_vim_fields());
        assert_eq!(s.weep_vim_ctrl_keys(), None);
        let s = Settings::parse(r#"{"vimEmulationEnabled": true}"#).unwrap();
        assert!(s.vim_emulation_enabled());
        assert!(s.weep_vim_lists());
        assert!(s.weep_vim_fields());
        let s = Settings::parse(
            r#"{"vimEmulationEnabled": true, "weep.vim.lists": false, "weep.vim.ctrlKeys": "DUv v["}"#,
        )
        .unwrap();
        assert!(!s.weep_vim_lists());
        assert!(s.weep_vim_fields());
        assert_eq!(s.weep_vim_ctrl_keys(), Some(vec!['d', 'u', 'v', '[']));
    }

    #[test]
    fn the_rc_file_and_the_state_follow_vim_mode() {
        let s = Settings::parse(r#"{"weep.vim.rcFile": "~/v", "weep.vim.persistState": true}"#)
            .unwrap();
        assert_eq!(s.weep_vim_rc_file(), None);
        assert!(!s.weep_vim_persist_state());
        let s = Settings::parse(r#"{"vimEmulationEnabled": true}"#).unwrap();
        assert_eq!(s.weep_vim_rc_file(), None);
        assert!(s.weep_vim_persist_state());
        let s = Settings::parse(
            r#"{"vimEmulationEnabled": true, "weep.vim.rcFile": " ~/.vimrc.weep ", "weep.vim.persistState": false}"#,
        )
        .unwrap();
        assert_eq!(s.weep_vim_rc_file().as_deref(), Some("~/.vimrc.weep"));
        assert!(!s.weep_vim_persist_state());
        // The Settings page's empty field is no file.
        let s = Settings::parse(r#"{"vimEmulationEnabled": true, "weep.vim.rcFile": ""}"#).unwrap();
        assert_eq!(s.weep_vim_rc_file(), None);
    }
}
