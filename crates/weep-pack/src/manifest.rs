//! `pack.toml`: what a pack is and what it asks for (`docs/plugins.md`,
//! "The pack format" and "Capabilities"). A key the format does not know
//! refuses the pack, a capability's included: a pack never gets less than
//! it thinks it asked for without being told.

use crate::capabilities::{valid_id, Capabilities};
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
    /// The parts its component exports, for a pack with code: each must
    /// be one of the component's exports, and each export one of these
    /// (`weep --check-pack` compares them; the app does at load).
    #[serde(default)]
    pub parts: Vec<CodePart>,
    #[serde(default)]
    pub capabilities: Capabilities,
    /// How to get the programs its `processes` lists when one is missing:
    /// said beside the notice that one was not found, and run only on the
    /// user's click (rule 4 of admission).
    #[serde(default)]
    pub install: Option<Install>,
}

/// A pack's install line (`[install]` in `pack.toml`), as a language
/// server row has one: the line shown, and optionally the package manager
/// that can put the programs into a folder of WEEP's own
/// (`pack-tools/<id>/` in WEEP's config folder), which the pack's
/// processes are then looked for in first.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Install {
    /// What a user would type, shown as it is; never run as a line.
    pub line: String,
    #[serde(default)]
    pub into_folder: Option<IntoFolder>,
}

/// What a package manager installs into WEEP's folder for a pack.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct IntoFolder {
    /// The manager: `npm`, the one WEEP knows to install into a folder
    /// (`npm install --prefix <folder> <packages>`).
    pub manager: String,
    /// The packages, as the manager names them.
    pub packages: Vec<String>,
}

/// The package managers an `[install]` may name.
pub const MANAGERS: &[&str] = &["npm"];

/// A part of the world a component exports (`wit/pack.wit`'s interfaces).
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum CodePart {
    Actions,
    TestRunner,
    BuildTool,
    ManifestHelp,
    /// `weep:pack@0.2.0` on (step 5): what a pack shows, as data.
    Tool,
    Status,
    Settings,
    CodeVision,
    Goto,
}

impl CodePart {
    pub const ALL: [CodePart; 9] = [
        CodePart::Actions,
        CodePart::TestRunner,
        CodePart::BuildTool,
        CodePart::ManifestHelp,
        CodePart::Tool,
        CodePart::Status,
        CodePart::Settings,
        CodePart::CodeVision,
        CodePart::Goto,
    ];

    /// The first world that has it: `weep:pack@0.1.0`'s four, the rest
    /// `0.2.0`'s.
    pub fn since(self) -> &'static str {
        match self {
            CodePart::Actions
            | CodePart::TestRunner
            | CodePart::BuildTool
            | CodePart::ManifestHelp => "weep:pack@0.1.0",
            _ => "weep:pack@0.2.0",
        }
    }

    /// Whether a component written against `world` can export it. Worlds
    /// compare by their version's numbers.
    pub fn in_world(self, world: &str) -> bool {
        let version = |w: &str| -> Option<Vec<u64>> {
            w.strip_prefix("weep:pack@")?
                .split('.')
                .map(|n| n.parse().ok())
                .collect()
        };
        match (version(world), version(self.since())) {
            (Some(w), Some(since)) => w >= since,
            _ => false,
        }
    }

    /// The name the manifest and the world give it.
    pub fn name(self) -> &'static str {
        match self {
            CodePart::Actions => "actions",
            CodePart::TestRunner => "test-runner",
            CodePart::BuildTool => "build-tool",
            CodePart::ManifestHelp => "manifest-help",
            CodePart::Tool => "tool",
            CodePart::Status => "status",
            CodePart::Settings => "settings",
            CodePart::CodeVision => "code-vision",
            CodePart::Goto => "goto",
        }
    }
}

/// What is wrong between the parts a manifest declares and those its
/// component exports: an export it does not declare, a part it declares
/// that the component lacks.
pub fn part_problems(declared: &[CodePart], exported: &[CodePart]) -> Vec<String> {
    let mut out = Vec::new();
    for part in CodePart::ALL {
        match (declared.contains(&part), exported.contains(&part)) {
            (true, false) => out.push(format!(
                "`parts` declares {} but the component does not export it",
                part.name()
            )),
            (false, true) => out.push(format!(
                "the component exports {} but `parts` does not declare it",
                part.name()
            )),
            _ => {}
        }
    }
    out
}

impl Manifest {
    /// The manifest in `text`, or what is wrong with it.
    pub fn parse(text: &str) -> Result<Manifest, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    /// What is wrong with a manifest that parsed: each a reason it is
    /// refused. `worlds` are the worlds this build's host speaks, none
    /// without the `plugins` feature.
    pub fn problems(&self, worlds: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        if !valid_id(&self.id) {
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
        match &self.world {
            Some(world) => {
                let shape = world.strip_prefix("weep:pack@").is_some_and(is_version);
                if !shape {
                    out.push(format!(
                        "the world {world:?} is not weep:pack@major.minor.patch"
                    ));
                } else if worlds.is_empty() {
                    out.push(format!(
                        "it has code (world {world}), and this build of WEEP runs no pack code \
                         (built without the `plugins` feature)"
                    ));
                } else if !worlds.contains(&world.as_str()) {
                    out.push(format!(
                        "the world {world} is not one this WEEP speaks ({})",
                        worlds.join(", ")
                    ));
                }
                if self.parts.is_empty() {
                    out.push("it has a world but `parts` declares nothing".to_string());
                }
                if shape {
                    for part in self.parts.iter().filter(|p| !p.in_world(world)) {
                        out.push(format!(
                            "`parts` declares {}, which {world} does not have (it is {}'s)",
                            part.name(),
                            part.since()
                        ));
                    }
                }
            }
            None if !self.parts.is_empty() => {
                out.push("`parts` declares code but there is no `world`".to_string());
            }
            None => {}
        }
        let mut seen = Vec::new();
        for part in &self.parts {
            if seen.contains(part) {
                out.push(format!("`parts` lists {} twice", part.name()));
            }
            seen.push(*part);
        }
        if let Err(e) = self.capabilities.check() {
            out.push(e);
        }
        if let Some(install) = &self.install {
            out.extend(install_problems(install, &self.capabilities));
        }
        out
    }
}

/// What is wrong with an `[install]`: a line on one line, a manager WEEP
/// knows, packages that are names (never an option of the manager's).
fn install_problems(install: &Install, caps: &Capabilities) -> Vec<String> {
    let mut out = Vec::new();
    if caps.processes.is_empty() {
        out.push("`[install]` is for the programs `processes` lists, and it lists none".into());
    }
    let line = install.line.trim();
    if line.is_empty() || line.contains(['\n', '\r', '\0']) || line.len() > 1000 {
        out.push("`[install]`'s `line` is not one line of text".into());
    }
    if let Some(folder) = &install.into_folder {
        if !MANAGERS.contains(&folder.manager.as_str()) {
            out.push(format!(
                "`[install]` names the manager {:?}; WEEP installs into its folder with {}",
                folder.manager,
                MANAGERS.join(", ")
            ));
        }
        if folder.packages.is_empty() {
            out.push("`[install]`'s `into_folder` names no package".into());
        }
        for p in &folder.packages {
            if p.is_empty()
                || p.starts_with('-')
                || p.chars().any(|c| c.is_whitespace() || c.is_control())
                || p.len() > 214
            {
                out.push(format!(
                    "`[install]` names the package {p:?}, which is not a name"
                ));
            }
        }
    }
    out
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

    const HOST: &[&str] = &["weep:pack@0.1.0"];

    #[test]
    fn a_manifest_is_read_and_checked() {
        let m = Manifest::parse(
            "id = \"zig\"\nname = \"Zig\"\nversion = \"0.2.0\"\n\n[capabilities]\nreadDocument = true\nprocesses = [\"zig\"]\n",
        )
        .unwrap();
        assert_eq!(m.id, "zig");
        assert!(m.capabilities.read_document && !m.capabilities.edit_document);
        assert!(!m.capabilities.runs_anything());
        assert!(m.problems(&[]).is_empty(), "{:?}", m.problems(&[]));
    }

    #[test]
    fn an_install_line_is_read_and_checked() {
        let head = "id = \"zig\"\nname = \"Zig\"\nversion = \"0.2.0\"\n";
        let caps = "[capabilities]\nprocesses = [\"zls\"]\n";
        let m = Manifest::parse(&format!(
            "{head}{caps}[install]\nline = \"npm install -g zls\"\ninto_folder = {{ manager = \"npm\", packages = [\"zls\"] }}\n"
        ))
        .unwrap();
        let install = m.install.as_ref().unwrap();
        assert_eq!(install.line, "npm install -g zls");
        assert_eq!(install.into_folder.as_ref().unwrap().packages, ["zls"]);
        assert!(m.problems(&[]).is_empty(), "{:?}", m.problems(&[]));
        // A line alone is shown and never run.
        let m = Manifest::parse(&format!(
            "{head}{caps}[install]\nline = \"brew install zls\"\n"
        ))
        .unwrap();
        assert!(m.problems(&[]).is_empty());
        let problems = |text: &str| {
            Manifest::parse(&format!("{head}{text}"))
                .unwrap()
                .problems(&[])
        };
        assert!(problems("[install]\nline = \"x\"\n")[0].contains("lists none"));
        let bad = problems(&format!(
            "{caps}[install]\nline = \"\"\ninto_folder = {{ manager = \"sh\", packages = [\"--global\", \"a b\"] }}\n"
        ));
        assert_eq!(bad.len(), 4, "{bad:?}");
        assert!(bad[0].contains("one line") && bad[1].contains("\"sh\""));
        assert!(bad[2].contains("--global") && bad[3].contains("a b"));
        assert!(Manifest::parse(&format!(
            "{head}{caps}[install]\nline = \"x\"\nrun = \"x\"\n"
        ))
        .is_err());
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
        let err = Manifest::parse(
            "id = \"a\"\nname = \"A\"\nversion = \"1.0.0\"\n[capabilities]\nnetwork = true\n",
        )
        .unwrap_err();
        assert!(err.contains("network"), "{err}");
        let err = Manifest::parse(
            "id = \"a\"\nname = \"A\"\nversion = \"1.0.0\"\nworld = \"weep:pack@0.1.0\"\nparts = [\"painting\"]\n",
        )
        .unwrap_err();
        assert!(err.contains("painting"), "{err}");
        assert!(
            Manifest::parse("id = \"a\"\nname = \"A\"\n").is_err(),
            "no version"
        );
    }

    #[test]
    fn what_a_manifest_may_not_say() {
        let m = |extra: &str, worlds: &[&str]| {
            Manifest::parse(&format!(
                "id = \"a\"\nname = \"A\"\nversion = \"1.0.0\"\n{extra}"
            ))
            .unwrap()
            .problems(worlds)
        };
        let code = "world = \"weep:pack@0.1.0\"\nparts = [\"actions\"]";
        assert!(m(code, HOST).is_empty(), "{:?}", m(code, HOST));
        let without = m(code, &[]);
        assert_eq!(without.len(), 1);
        assert!(without[0].contains("`plugins` feature"), "{without:?}");
        let newer = m("world = \"weep:pack@0.2.0\"\nparts = [\"actions\"]", HOST);
        assert!(newer[0].contains("not one this WEEP speaks"), "{newer:?}");
        assert!(
            m("world = \"wasi:cli@0.2.0\"\nparts = [\"actions\"]", HOST)[0]
                .contains("not weep:pack")
        );
        assert!(m("world = \"weep:pack@0.1.0\"", HOST)[0].contains("declares nothing"));
        assert!(m("parts = [\"actions\"]", HOST)[0].contains("no `world`"));
        assert!(m(
            "world = \"weep:pack@0.1.0\"\nparts = [\"actions\", \"actions\"]",
            HOST
        )[0]
        .contains("twice"));
        assert!(m("[capabilities]\nprocesses = [\"rm -rf\"]", HOST)[0].contains("command line"));
        assert!(m("[capabilities]\nprocesses = [\"/opt/my tools/x\"]", HOST).is_empty());
        let shell = Manifest::parse(
            "id = \"a\"\nname = \"A\"\nversion = \"1.0.0\"\n[capabilities]\nprocesses = [\"bash.exe\"]\n",
        )
        .unwrap();
        assert!(shell.capabilities.runs_anything());
        for bad in ["My Pack", "a_b", "", "é", "a:b", &"x".repeat(65)] {
            assert!(!valid_id(bad), "{bad}");
        }
        assert!(valid_id("c-cpp"));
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

    #[test]
    fn declared_parts_against_exports() {
        use CodePart::*;
        assert!(part_problems(&[Actions, TestRunner], &[TestRunner, Actions]).is_empty());
        let p = part_problems(&[Actions, BuildTool], &[Actions, TestRunner]);
        assert_eq!(p.len(), 2, "{p:?}");
        assert!(p[0].contains("test-runner") && p[0].contains("does not declare"));
        assert!(p[1].contains("build-tool") && p[1].contains("does not export"));
    }
}
