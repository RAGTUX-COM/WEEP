//! What the user granted each of their packs (`docs/plugins.md`,
//! "Capabilities"): the capabilities a pack's manifest asked for when it
//! was last enabled, kept in `packs-granted.json` in WEEP's config folder
//! (never a workspace's). A new version that asks for more ([`Capabilities::widens`])
//! is left off until the user enables it again, at start, on an install
//! over an installed pack and whenever the packs are loaded again.
//!
//! A pack enabled with no record (by hand in the settings file, or before
//! this file was kept) is taken as granted what it asks for now: the
//! user's own settings enabled it.

use crate::Capabilities;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The file's name in WEEP's config folder.
pub const FILE: &str = "packs-granted.json";

/// The records, by pack id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Granted {
    packs: BTreeMap<String, Capabilities>,
}

impl Granted {
    /// The file in WEEP's config folder.
    pub fn file() -> Option<PathBuf> {
        Some(weep_settings::weep_config_dir()?.join(FILE))
    }

    /// The records in `file`; none when it is missing or unreadable (each
    /// enabled pack is then granted what it asks for now).
    pub fn read(file: &Path) -> Granted {
        let Ok(text) = std::fs::read_to_string(file) else {
            return Granted::default();
        };
        let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&text) else {
            return Granted::default();
        };
        let packs = map
            .into_iter()
            .filter_map(|(id, caps)| Some((id, serde_json::from_value(caps).ok()?)))
            .collect();
        Granted { packs }
    }

    pub fn write(&self, file: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(&self.packs).map_err(std::io::Error::other)?;
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(file, text + "\n")
    }

    /// What pack `id` was granted, if it was ever enabled.
    pub fn of(&self, id: &str) -> Option<&Capabilities> {
        self.packs.get(id)
    }

    /// Records `caps` as what the user granted pack `id`.
    pub fn grant(&mut self, id: &str, caps: &Capabilities) {
        self.packs.insert(id.to_string(), caps.clone());
    }

    /// The record of a removed pack taken away.
    pub fn forget(&mut self, id: &str) {
        self.packs.remove(id);
    }

    /// What `caps` asks for beyond the record of pack `id`, in the Plugins
    /// tab's words: empty when it asks for nothing more, or has no record.
    pub fn more(&self, id: &str, caps: &Capabilities) -> Vec<String> {
        let Some(old) = self.of(id) else {
            return Vec::new();
        };
        if !caps.widens(old) {
            return Vec::new();
        }
        let before: Vec<String> = old.grants().into_iter().map(|g| g.words).collect();
        let more: Vec<String> = caps
            .grants()
            .into_iter()
            .map(|g| g.words)
            .filter(|w| !before.contains(w))
            .collect();
        if more.is_empty() {
            vec!["more than before".to_string()]
        } else {
            more
        }
    }
}

/// Records in the file at once: `id` granted `caps` (the Plugins tab's
/// switch turned it on, the user having seen what it asks for).
pub fn grant_now(file: &Path, id: &str, caps: &Capabilities) -> std::io::Result<()> {
    let mut granted = Granted::read(file);
    granted.grant(id, caps);
    granted.write(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps(read: bool, processes: &[&str]) -> Capabilities {
        Capabilities {
            read_document: read,
            processes: processes.iter().map(|p| p.to_string()).collect(),
            ..Capabilities::default()
        }
    }

    #[test]
    fn a_record_is_kept_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sub").join(FILE);
        assert_eq!(Granted::read(&file), Granted::default());
        grant_now(&file, "zig", &caps(true, &["zig"])).unwrap();
        grant_now(&file, "tap", &caps(false, &[])).unwrap();
        let read = Granted::read(&file);
        assert_eq!(read.of("zig"), Some(&caps(true, &["zig"])));
        assert_eq!(read.of("tap"), Some(&caps(false, &[])));
        assert_eq!(read.of("other"), None);
        let mut less = read.clone();
        less.forget("zig");
        assert_eq!(less.of("zig"), None);
        // A broken file is no record at all.
        std::fs::write(&file, "{ not json").unwrap();
        assert_eq!(Granted::read(&file), Granted::default());
    }

    #[test]
    fn more_says_what_a_new_version_adds() {
        let mut granted = Granted::default();
        assert!(
            granted.more("zig", &caps(true, &["zig"])).is_empty(),
            "no record"
        );
        granted.grant("zig", &caps(false, &["zig"]));
        assert!(granted.more("zig", &caps(false, &["zig"])).is_empty());
        assert!(granted.more("zig", &caps(false, &[])).is_empty(), "less");
        assert_eq!(
            granted.more("zig", &caps(true, &["zig"])),
            ["Read the document it is asked about"]
        );
        assert_eq!(
            granted.more("zig", &caps(false, &["zig", "sh"])),
            ["Run programs: zig, sh; may run any program"]
        );
    }
}
