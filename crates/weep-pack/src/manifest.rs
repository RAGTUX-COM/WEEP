//! `pack.toml`: what a pack is and what it asks for (`docs/plugins.md`,
//! "The pack format" and "Capabilities"). A key the format does not know
//! refuses the pack, a capability's included: a pack never gets less than
//! it thinks it asked for without being told.

use serde::Deserialize;

/// A pack's manifest.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// ASCII letters, digits and `-`; the pack's folder's name.
    pub id: String,
    /// What the Plugins page calls it.
    pub name: String,
    /// The pack's own version, `major.minor.patch`.
    pub version: String,
    #[serde(default)]
    pub description: Option<String>,
    /// The WIT world its component is written against
    /// (`weep:pack@0.1.0`), for a pack with code (step 3).
    #[serde(default)]
    pub world: Option<String>,
    #[serde(default)]
    pub capabilities: Capabilities,
}

/// What a pack's code may do. Each is off unless the manifest says so.
/// Nothing runs a pack's code yet (step 3); they are read and checked now
/// so that a pack written today keeps its meaning.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Capabilities {
    #[serde(default)]
    pub read_document: bool,
    #[serde(default)]
    pub edit_document: bool,
    #[serde(default)]
    pub read_workspace: bool,
    #[serde(default)]
    pub write_workspace: bool,
    /// Its own `data/` folder.
    #[serde(default)]
    pub data: bool,
    /// The programs it may start, by name (decision 4); never a shell line.
    #[serde(default)]
    pub processes: Vec<String>,
    /// Never granted, for now: `true` refuses the pack.
    #[serde(default)]
    pub network: bool,
}

/// Programs that run whatever they are handed: a pack listing one is shown
/// as one that "may run any program" (`docs/plugins.md`).
const ANY_PROGRAM: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "fish",
    "dash",
    "cmd",
    "powershell",
    "pwsh",
    "node",
    "deno",
    "bun",
    "python",
    "python3",
    "perl",
    "ruby",
    "env",
];

impl Capabilities {
    /// Whether it asks for nothing.
    pub fn none(&self) -> bool {
        *self == Capabilities::default()
    }

    /// Whether one of [`Capabilities::processes`] runs any program it is
    /// handed (a shell, an interpreter).
    pub fn may_run_any_program(&self) -> bool {
        self.processes.iter().any(|p| {
            let p = p.strip_suffix(".exe").unwrap_or(p);
            ANY_PROGRAM.contains(&p)
        })
    }
}

/// Whether `id` is a pack id: ASCII letters, digits and `-`, not empty.
pub fn is_pack_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// The worlds this WEEP speaks. None yet: no pack code runs before step 3.
pub const WORLDS: &[&str] = &[];

impl Manifest {
    /// The manifest in `text`, or what is wrong with it.
    pub fn parse(text: &str) -> Result<Manifest, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    /// What is wrong with a manifest that parsed: each a reason it is
    /// refused.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !is_pack_id(&self.id) {
            out.push(format!(
                "the id {:?} is not ASCII letters, digits and `-`",
                self.id
            ));
        }
        if self.name.trim().is_empty() {
            out.push("the name is empty".to_string());
        }
        if !is_version(&self.version) {
            out.push(format!(
                "the version {:?} is not major.minor.patch",
                self.version
            ));
        }
        if let Some(world) = &self.world {
            let shape = world.strip_prefix("weep:pack@").is_some_and(is_version);
            if !shape {
                out.push(format!(
                    "the world {world:?} is not weep:pack@major.minor.patch"
                ));
            } else if !WORLDS.contains(&world.as_str()) {
                out.push(format!(
                    "the world {world} is not one this WEEP speaks (it runs no pack code yet)"
                ));
            }
        }
        if self.capabilities.network {
            out.push("`network` is never granted".to_string());
        }
        for program in &self.capabilities.processes {
            if program.trim().is_empty() || program.chars().any(char::is_whitespace) {
                out.push(format!(
                    "`processes` names {program:?}: a program's name, not a command line"
                ));
            }
        }
        out
    }
}

/// `major.minor.patch`, each a number, with an optional `-pre` after.
fn is_version(v: &str) -> bool {
    let core = v
        .split_once('-')
        .map_or(v, |(core, pre)| if pre.is_empty() { "" } else { core });
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_is_read_and_checked() {
        let m = Manifest::parse(
            "id = \"zig\"\nname = \"Zig\"\nversion = \"0.2.0\"\n\n[capabilities]\nreadDocument = true\nprocesses = [\"zig\"]\n",
        )
        .unwrap();
        assert_eq!(m.id, "zig");
        assert!(m.capabilities.read_document && !m.capabilities.edit_document);
        assert!(!m.capabilities.may_run_any_program());
        assert!(m.problems().is_empty(), "{:?}", m.problems());
    }

    #[test]
    fn an_unknown_key_or_capability_refuses_the_pack() {
        let err = Manifest::parse(
            "id = \"a\"\nname = \"A\"\nversion = \"1.0.0\"\n[capabilities]\nclipboard = true\n",
        )
        .unwrap_err();
        assert!(err.contains("clipboard"), "{err}");
        let err =
            Manifest::parse("id = \"a\"\nname = \"A\"\nversion = \"1.0.0\"\nauthor = \"me\"\n")
                .unwrap_err();
        assert!(err.contains("author"), "{err}");
        assert!(
            Manifest::parse("id = \"a\"\nname = \"A\"\n").is_err(),
            "no version"
        );
    }

    #[test]
    fn what_a_manifest_may_not_say() {
        let m = |extra: &str| {
            Manifest::parse(&format!(
                "id = \"a\"\nname = \"A\"\nversion = \"1.0.0\"\n{extra}"
            ))
            .unwrap()
            .problems()
        };
        assert_eq!(
            m("world = \"weep:pack@0.1.0\"").len(),
            1,
            "no world spoken yet"
        );
        assert!(m("world = \"wasi:cli@0.2.0\"")[0].contains("not weep:pack"));
        assert!(m("[capabilities]\nnetwork = true")[0].contains("never"));
        assert!(m("[capabilities]\nprocesses = [\"rm -rf\"]")[0].contains("command line"));
        let shell = Manifest::parse(
            "id = \"a\"\nname = \"A\"\nversion = \"1.0.0\"\n[capabilities]\nprocesses = [\"bash.exe\"]\n",
        )
        .unwrap();
        assert!(shell.capabilities.may_run_any_program());
        for bad in ["My Pack", "a_b", "", "é"] {
            assert!(!is_pack_id(bad), "{bad}");
        }
        assert!(is_pack_id("c-cpp"));
        for (v, ok) in [
            ("1.2.3", true),
            ("1.2.3-rc1", true),
            ("1.2", false),
            ("1.2.x", false),
            ("1.2.3-", false),
        ] {
            assert_eq!(is_version(v), ok, "{v}");
        }
    }
}
