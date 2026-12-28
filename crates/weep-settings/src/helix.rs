//! Helix mode's keys, all WEEP's own (Fleet 1.48 has no Helix mode: no
//! action id, settings key or documentation of it names one): the switch,
//! the config file, the Ctrl chords it takes from the keymap and the popup
//! of a pending key's continuations; and which of the two modal modes acts
//! when both are switched on.

use crate::Settings;

/// Which modal mode acts in the editors: one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modal {
    Off,
    Vim,
    Helix,
}

/// The rule for the two switches: Helix mode wins over vim mode, being the
/// one WEEP's own key turned on (vim's is Fleet's key, which a Fleet
/// settings file under WEEP's may carry along unasked).
pub fn modal(vim_enabled: bool, helix_enabled: bool) -> Modal {
    match (vim_enabled, helix_enabled) {
        (_, true) => Modal::Helix,
        (true, false) => Modal::Vim,
        (false, false) => Modal::Off,
    }
}

/// What to tell the user, once, when both switches are on.
pub const BOTH_MODES_NOTICE: &str =
    "Vim emulation and Helix mode are both on: Helix mode is the one in use. \
     Turn weep.helix.enabled off for Vim emulation.";

/// The Ctrl chords Helix mode takes from the keymap by default: its
/// scrolls, the jumplist, the number under the cursor, the window keys and
/// insert mode's register key. Ctrl+C (Helix's comment toggle) and Ctrl+S
/// (its jumplist save) stay WEEP's copy and save.
pub const HELIX_CTRL_CHORDS: &[char] = &['d', 'u', 'f', 'b', 'o', 'i', 'a', 'x', 'w', 'r'];

impl Settings {
    /// `weep.helix.enabled` (WEEP's own): Helix's modal, selection-first
    /// editing in the editors. Default false.
    pub fn weep_helix_enabled(&self) -> bool {
        self.bool("weep.helix.enabled").unwrap_or(false)
    }

    /// The modal mode in use ([`modal`]).
    pub fn modal(&self) -> Modal {
        modal(self.vim_emulation_enabled(), self.weep_helix_enabled())
    }

    /// Vim mode is the one in use: on, and Helix mode off.
    pub fn vim_acts(&self) -> bool {
        self.modal() == Modal::Vim
    }

    /// Helix mode is the one in use.
    pub fn helix_acts(&self) -> bool {
        self.modal() == Modal::Helix
    }

    /// `weep.helix.configFile` (WEEP's own): the Helix `config.toml` whose
    /// `[keys]` tables and `[editor]` options Helix mode reads, as a path
    /// (`~` for the home folder; a relative one is in WEEP's config
    /// folder). None (the default, or an empty string) for WEEP's own
    /// `helix.toml`, else Helix's own file's `[keys]` alone. Only while
    /// Helix mode is on.
    pub fn weep_helix_config_file(&self) -> Option<String> {
        if !self.weep_helix_enabled() {
            return None;
        }
        let path = self.str("weep.helix.configFile")?.trim();
        (!path.is_empty()).then(|| path.to_string())
    }

    /// `weep.helix.ctrlKeys` (WEEP's own): the Ctrl chords Helix mode takes
    /// from the keymap, as a string of their keys; None for the default,
    /// [`HELIX_CTRL_CHORDS`]. Upper case reads as lower case.
    pub fn weep_helix_ctrl_keys(&self) -> Option<Vec<char>> {
        let keys = self.str("weep.helix.ctrlKeys")?;
        let mut out: Vec<char> = Vec::new();
        for c in keys.chars().filter(|c| !c.is_whitespace()) {
            let c = c.to_ascii_lowercase();
            if !out.contains(&c) {
                out.push(c);
            }
        }
        Some(out)
    }

    /// `weep.helix.keyHints` (WEEP's own): the popup of the keys that may
    /// follow a pending one (Helix's `auto-info`). Default true.
    pub fn weep_helix_key_hints(&self) -> bool {
        self.bool("weep.helix.keyHints").unwrap_or(true)
    }

    /// `weep.helix.lists` (WEEP's own): with Helix mode the one in use, its
    /// moves in every list, by the code vim mode's have. Default true.
    pub fn weep_helix_lists(&self) -> bool {
        self.helix_acts() && self.bool("weep.helix.lists").unwrap_or(true)
    }

    /// `weep.helix.persistState` (WEEP's own): with Helix mode the one in
    /// use, the engine's registers and prompt histories are kept in
    /// `helix-state` in WEEP's config folder between runs. Default true.
    pub fn weep_helix_persist_state(&self) -> bool {
        self.helix_acts() && self.bool("weep.helix.persistState").unwrap_or(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_mode_at_a_time_and_helix_wins() {
        assert_eq!(modal(false, false), Modal::Off);
        assert_eq!(modal(true, false), Modal::Vim);
        assert_eq!(modal(false, true), Modal::Helix);
        assert_eq!(modal(true, true), Modal::Helix);
    }

    #[test]
    fn off_by_default_and_vim_is_as_it_was() {
        let s = Settings::parse("{}").unwrap();
        assert!(!s.weep_helix_enabled());
        assert_eq!(s.modal(), Modal::Off);
        assert!(s.weep_helix_key_hints());
        assert_eq!(s.weep_helix_ctrl_keys(), None);
        let s = Settings::parse(r#"{"vimEmulationEnabled": true}"#).unwrap();
        assert!(s.vim_acts() && !s.helix_acts());
        assert!(!s.weep_helix_persist_state() && !s.weep_helix_lists());
        assert!(s.weep_vim_lists() && s.weep_vim_fields() && s.weep_vim_persist_state());
    }

    #[test]
    fn with_both_on_vim_modes_own_keys_rest() {
        let s = Settings::parse(
            r#"{"vimEmulationEnabled": true, "weep.helix.enabled": true, "weep.vim.rcFile": "~/v",
                "weep.helix.configFile": " ~/h.toml ", "weep.helix.ctrlKeys": "DU c",
                "weep.helix.keyHints": false}"#,
        )
        .unwrap();
        assert!(s.helix_acts() && !s.vim_acts());
        assert!(s.weep_helix_persist_state() && s.weep_helix_lists());
        // Fleet's key still reads as written: only what acts changes.
        assert!(s.vim_emulation_enabled());
        assert!(!s.weep_vim_lists() && !s.weep_vim_fields() && !s.weep_vim_persist_state());
        assert_eq!(s.weep_vim_rc_file(), None);
        assert_eq!(s.weep_helix_config_file().as_deref(), Some("~/h.toml"));
        assert_eq!(s.weep_helix_ctrl_keys(), Some(vec!['d', 'u', 'c']));
        assert!(!s.weep_helix_key_hints());
        let s =
            Settings::parse(r#"{"weep.helix.enabled": true, "weep.helix.persistState": false}"#)
                .unwrap();
        assert!(!s.weep_helix_persist_state());
        // The config file is read only while the mode is on.
        let s = Settings::parse(r#"{"weep.helix.configFile": "~/h.toml"}"#).unwrap();
        assert_eq!(s.weep_helix_config_file(), None);
    }
}
