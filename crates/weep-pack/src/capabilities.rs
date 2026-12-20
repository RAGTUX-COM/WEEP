//! What a pack's manifest asks for (`docs/plugins.md`, "Capabilities"):
//! the `capabilities` table of `pack.toml`. Each is off unless the table
//! says `true`; `processes` is the list of programs the pack may start. A
//! key the format does not know refuses the pack, and so does `network`.
//!
//! The one type for the manifest and the host: `weep-plugin` re-exports
//! it, so the table a pack's folder is read with is the one its component
//! runs under, and neither crate pulls in the other's dependencies
//! (wasmtime stays out of this one).

use serde::{Deserialize, Serialize};

/// The capabilities table, deserialized with the manifest (its
/// `capabilities` field), then [`Capabilities::check`]ed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Capabilities {
    /// Read the document a call is about.
    #[serde(default)]
    pub read_document: bool,
    /// Edit it, as one undo step.
    #[serde(default)]
    pub edit_document: bool,
    /// Read and list files under the workspace's roots.
    #[serde(default)]
    pub read_workspace: bool,
    /// Change files under the roots that exist.
    #[serde(default)]
    pub write_workspace: bool,
    /// The pack's own data folder.
    #[serde(default)]
    pub data: bool,
    /// The programs it may start, by name or path, as written.
    #[serde(default)]
    pub processes: Vec<String>,
    /// Never granted for now; only `false` is accepted.
    #[serde(default, deserialize_with = "no_network")]
    pub network: bool,
}

fn no_network<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    match bool::deserialize(d)? {
        false => Ok(false),
        true => Err(serde::de::Error::custom(
            "`network` is not granted to packs; their servers reach the network as rows",
        )),
    }
}

/// One line of what a pack may do ([`Capabilities::grants`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub words: String,
    /// Said with a warning: it may run any program.
    pub warn: bool,
}

/// Programs that run whatever they are told: the Plugins page says "may
/// run any program" for a pack that lists one.
const RUN_ANYTHING: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "fish",
    "dash",
    "ksh",
    "csh",
    "tcsh",
    "nu",
    "cmd",
    "powershell",
    "pwsh",
    "env",
    "xargs",
    "nohup",
    "sudo",
    "doas",
    "node",
    "deno",
    "bun",
    "python",
    "python3",
    "perl",
    "ruby",
    "php",
    "lua",
    "npx",
    "nix-shell",
];

impl Capabilities {
    /// Whether it asks for nothing.
    pub fn none(&self) -> bool {
        *self == Capabilities::default()
    }

    /// What serde cannot say: every program a plain name or path, never a
    /// command line (a bare name with a space in it). The manifest's
    /// reader calls it after deserializing the table, the host again
    /// before it loads a pack.
    pub fn check(&self) -> Result<(), String> {
        for program in &self.processes {
            if program.trim().is_empty()
                || program.trim() != program
                || program.contains('\0')
                || program.len() > 4096
            {
                return Err(format!("`processes` lists an invalid program {program:?}"));
            }
            let path = program.contains(['/', '\\']);
            if !path && program.chars().any(char::is_whitespace) {
                return Err(format!(
                    "`processes` names {program:?}: a program's name, not a command line"
                ));
            }
        }
        Ok(())
    }

    /// Whether `program` is one the manifest lists, exactly as written.
    pub fn allows_program(&self, program: &str) -> bool {
        self.processes.iter().any(|p| p == program)
    }

    /// Whether a listed program runs whatever it is told (a shell, an
    /// interpreter), by its file name without an extension.
    pub fn runs_anything(&self) -> bool {
        self.processes.iter().any(|p| {
            let file = p.rsplit(['/', '\\']).next().unwrap_or(p);
            let stem = file.split('.').next().unwrap_or(file);
            RUN_ANYTHING.contains(&stem.to_ascii_lowercase().as_str())
        })
    }

    /// What the pack may do, in the words the Plugins page shows and
    /// `weep --check-pack` prints: one line per capability asked for, a
    /// shell or an interpreter among `processes` saying it may run any
    /// program (marked `warn`). The one wording of the capabilities.
    pub fn grants(&self) -> Vec<Grant> {
        let mut out = Vec::new();
        let mut grant = |words: String, warn: bool| out.push(Grant { words, warn });
        if self.read_document {
            grant("Read the document it is asked about".into(), false);
        }
        if self.edit_document {
            grant("Edit that document, as one undo step".into(), false);
        }
        if self.read_workspace {
            grant("Read the files of the workspace".into(), false);
        }
        if self.write_workspace {
            grant("Change the files of the workspace".into(), false);
        }
        if self.data {
            grant("Keep data in its own folder".into(), false);
        }
        if !self.processes.is_empty() {
            let list = self.processes.join(", ");
            if self.runs_anything() {
                grant(format!("Run programs: {list}; may run any program"), true);
            } else {
                grant(format!("Run programs: {list}"), false);
            }
        }
        out
    }

    /// Whether these capabilities ask for anything `old` did not: a new
    /// version that does is left disabled until the user enables it again.
    pub fn widens(&self, old: &Capabilities) -> bool {
        (self.read_document && !old.read_document)
            || (self.edit_document && !old.edit_document)
            || (self.read_workspace && !old.read_workspace)
            || (self.write_workspace && !old.write_workspace)
            || (self.data && !old.data)
            || self.processes.iter().any(|p| !old.allows_program(p))
    }
}

/// A pack's id, and the id of one of its actions or test runners: ASCII
/// letters, digits and `-`, 1 to 64 of them (`docs/plugins.md`, "Ids").
/// A pack's id is its folder's name; its actions are `<id>:<action>`.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
