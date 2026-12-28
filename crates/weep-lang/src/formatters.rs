//! The tools that format or fix a file beside its language server (the web
//! pack's step 2, `docs/web/format.md`): a row each, in the order a
//! reformat runs them, which is WebStorm's order of its on-save actions
//! (its `02-run-tools.md`, 6.6: Stylelint's fix, ESLint's fix, Prettier).
//! What a row runs on is decided by Fleet's own keys, not by a language:
//! its mode and its glob of files. The keys are named by Fleet's
//! `documentation.yaml`; the labels and defaults were seen on Fleet's
//! "On reformat" page (`docs/web/format.md`, "Ids and settings keys"); the
//! mode's JSON values (`Auto`, `Disabled`, `Enabled`) are an estimate, no
//! source WEEP may read naming them. A file whose language has no row
//! yet (CSS before the web pack's step 3) is still a Stylelint file by its
//! glob.
//!
//! The rows are packs' `[[formatter]]` tables: the bundled `web` pack's
//! three (`packs/web/languages.toml`), then any a user's pack adds.
//!
//! In Fleet these are the "On reformat" tools: `reformat-code` runs them,
//! and `editor.formatOnSave` runs the reformat before a save.

use super::Install;

/// A tool's mode, Fleet's dropdown's three choices. The JSON spellings are
/// an estimate (`docs/web/format.md`): Fleet's page shows the labels
/// "If detected (run if found in the project)" and "Never", not the values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// "If detected": the tool runs where the project has it.
    Auto,
    /// "Never".
    Disabled,
    /// The tool runs on every file its glob takes, and a missing one is
    /// said.
    Enabled,
}

impl Mode {
    /// The value as `settings.json` holds it (an estimate).
    pub const fn key(self) -> &'static str {
        match self {
            Mode::Auto => "Auto",
            Mode::Disabled => "Disabled",
            Mode::Enabled => "Enabled",
        }
    }

    /// A value of the key; `None` for anything else (the row's default
    /// then holds).
    pub fn parse(value: &str) -> Option<Mode> {
        [Mode::Auto, Mode::Disabled, Mode::Enabled]
            .into_iter()
            .find(|m| m.key().eq_ignore_ascii_case(value))
    }
}

/// How a tool is run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Runs {
    /// Its command line, the file's unsaved text on standard input and the
    /// result on standard output.
    Cli(Cli),
    /// A code action of a server running on the file, whose kind fixes
    /// everything it can (ESLint's `source.fixAll.eslint`).
    Server {
        /// The server's row ([`crate::Server::id`]).
        server: &'static str,
        /// The code action kind asked for.
        kind: &'static str,
    },
}

/// Where a project keeps its own copy of a tool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// An npm package its `package.json` lists, installed in a
    /// `node_modules` at or above it.
    #[default]
    Npm,
    /// The C# and F# pack: a .NET local tool its tool manifest
    /// (`.config/dotnet-tools.json` or `dotnet-tools.json`) lists, restored
    /// into the NuGet packages folder, run as `dotnet tool run <command>`.
    DotnetTool,
}

/// A program that takes the text on standard input: an npm package's, or
/// a .NET tool's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cli {
    /// The package: its folder under `node_modules`, or the .NET tool's
    /// package id in a tool manifest.
    pub package: &'static str,
    /// The program's name (the package's `bin` entry, and on `PATH`).
    pub program: &'static str,
    /// Its arguments; `{file}` is the file's path, which the tool reads
    /// its configuration and ignore files for.
    pub args: &'static [&'static str],
    /// The arguments that limit it to a range of the text (start, end),
    /// each followed by an offset in UTF-16 units (JavaScript's string
    /// indices); `None` for a tool that takes no range.
    pub range: Option<(&'static str, &'static str)>,
    /// The exit codes whose standard output, when it is not empty, is the
    /// new text: Stylelint exits 2 when problems are left after its fixes
    /// and still prints the fixed text.
    pub text_exits: &'static [i32],
    /// An exit code that says the project has not configured the tool
    /// (Stylelint's 78): quiet where the mode is `Auto`.
    pub unconfigured_exit: Option<i32>,
    /// Whether an empty output after success leaves the text as it is
    /// (Stylelint prints nothing for an ignored file; Prettier prints the
    /// input back).
    pub empty_is_unchanged: bool,
    /// Where the project's own copy is.
    pub source: Source,
    /// Configuration files (names, in the file's folder or one above it)
    /// that also make the tool the project's where its own copy is not
    /// found: then the program the user named or the one on `PATH` runs
    /// under `Auto` (CSharpier's `.csharpierrc*`). Empty for a tool that
    /// is the project's only by its own copy.
    pub configs: &'static [&'static str],
    /// The environment of a family of tools its process gets, by name, as a
    /// server row's (`dotnet`, `weep_toolchain::environment_of`).
    pub environment: Option<&'static str>,
}

/// An argument of a tool that its server takes as a setting: goimports'
/// `-local <prefixes>` is gopls' `local`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Param {
    /// The argument as the tool spells it, with its dashes (`-local`); it
    /// takes one value, the next word or what follows its `=`.
    pub flag: &'static str,
    /// The server's setting the value goes to, in its own section.
    pub setting: &'static str,
}

/// What a settings file holds under a row's mode key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeValue<'a> {
    /// A string: one of Fleet's three modes.
    Text(&'a str),
    /// A boolean: a row whose mode is a switch ([`Formatter::mode_switch`]).
    Switch(bool),
}

/// One tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formatter {
    /// The row's key, for notices and the document's own tables.
    pub id: &'static str,
    /// What messages call it.
    pub name: &'static str,
    /// Fleet's mode key, and the mode where the key is not set.
    pub mode_key: &'static str,
    pub mode_default: Mode,
    /// Whether the mode key holds a boolean, not one of the three modes
    /// (Fleet's `go.imports`): `true` is [`Mode::Enabled`], `false`
    /// [`Mode::Disabled`], and the default one of those two. The "On
    /// reformat" row is then a checkbox.
    pub mode_switch: bool,
    /// Fleet's glob key (relative to the workspace's root), where the
    /// tool has one, and the glob's default as Fleet's page shows it,
    /// spaces and all; with no key the default is the glob.
    pub glob_key: Option<&'static str>,
    pub glob_default: &'static str,
    /// Fleet's key for a program the user names (an absolute path).
    pub binary_key: Option<&'static str>,
    /// Fleet's key for more arguments of the tool (`go.imports.params`),
    /// and, for a server's tool, the arguments that are settings of the
    /// server ([`Formatter::server_params`]); an argument not among them
    /// has nothing to go to and is passed over.
    pub params_key: Option<&'static str>,
    pub params: &'static [Param],
    pub runs: Runs,
    /// Whether it stands in for the language server's formatter where it
    /// runs (the owner's decision 5: Prettier where the project has it,
    /// else the server's formatter).
    pub reformats: bool,
    /// The line that adds it to a project, said once when the mode is
    /// `Enabled` and it is not found.
    pub install: Option<Install>,
}

impl Formatter {
    /// The row's mode for what its mode key holds (`None`: not set). A
    /// value of the wrong form, or one Fleet does not have, leaves the
    /// default.
    pub fn mode_of(&self, value: Option<ModeValue>) -> Mode {
        let read = match value {
            Some(ModeValue::Switch(on)) if self.mode_switch => {
                Some(if on { Mode::Enabled } else { Mode::Disabled })
            }
            Some(ModeValue::Text(s)) if !self.mode_switch => Mode::parse(s),
            _ => None,
        };
        read.unwrap_or(self.mode_default)
    }

    /// The server's settings the words under [`Formatter::params_key`]
    /// name (`["-local", "example.com"]`: `local` = `example.com`), in the
    /// row's order; a flag is taken with one dash or two, its value from
    /// the next word or after `=`, the last one written winning.
    pub fn server_params(&self, words: &[&str]) -> Vec<(&'static str, String)> {
        let mut out: Vec<(&'static str, String)> = Vec::new();
        for param in self.params {
            let name = param.flag.trim_start_matches('-');
            let mut value = None;
            let mut at = 0;
            while at < words.len() {
                let word = words[at];
                at += 1;
                let Some(rest) = word
                    .strip_prefix("--")
                    .or_else(|| word.strip_prefix('-'))
                    .and_then(|w| w.strip_prefix(name))
                else {
                    continue;
                };
                if let Some(v) = rest.strip_prefix('=') {
                    value = Some(v.to_string());
                } else if rest.is_empty() && at < words.len() {
                    value = Some(words[at].to_string());
                    at += 1;
                }
            }
            out.extend(value.map(|v| (param.setting, v)));
        }
        out
    }

    /// The mode key's default as a JSON literal, for the Settings page.
    pub fn mode_default_literal(&self) -> String {
        if self.mode_switch {
            (self.mode_default == Mode::Enabled).to_string()
        } else {
            format!("\"{}\"", self.mode_default.key())
        }
    }

    /// The command line tool, when it is one.
    pub fn cli(&self) -> Option<&Cli> {
        match &self.runs {
            Runs::Cli(cli) => Some(cli),
            Runs::Server { .. } => None,
        }
    }
}

/// Every tool, in the order a reformat runs them ([`formatters`]).
pub const FORMATTERS: crate::Every<Formatter> = crate::Every(formatters);

pub use crate::registry::formatters;

/// The tool with this id.
pub fn formatter(id: &str) -> Option<&'static Formatter> {
    FORMATTERS.iter().find(|f| f.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mode_values_round_trip() {
        for mode in [Mode::Auto, Mode::Disabled, Mode::Enabled] {
            assert_eq!(Mode::parse(mode.key()), Some(mode));
        }
        assert_eq!(Mode::parse("enabled"), Some(Mode::Enabled));
        assert_eq!(Mode::parse("OnSave"), None);
    }

    #[test]
    fn a_switch_rows_mode_is_a_boolean() {
        // Fleet's `go.imports`: a boolean key, no glob key, a server's
        // code action; off until the user turns it on.
        let row = formatter("goimports").unwrap();
        assert!(row.mode_switch && row.glob_key.is_none() && !row.reformats);
        assert_eq!(row.mode_key, "go.imports");
        assert_eq!(row.mode_of(None), Mode::Disabled);
        assert_eq!(row.mode_default_literal(), "false");
        assert_eq!(row.mode_of(Some(ModeValue::Switch(true))), Mode::Enabled);
        assert_eq!(row.mode_of(Some(ModeValue::Switch(false))), Mode::Disabled);
        // A string is no value of a switch, a boolean none of a mode.
        assert_eq!(
            row.mode_of(Some(ModeValue::Text("Enabled"))),
            Mode::Disabled
        );
        let prettier = formatter("prettier").unwrap();
        assert!(!prettier.mode_switch);
        assert_eq!(prettier.mode_of(Some(ModeValue::Switch(false))), Mode::Auto);
        assert_eq!(
            prettier.mode_of(Some(ModeValue::Text("Disabled"))),
            Mode::Disabled
        );
        assert_eq!(prettier.mode_default_literal(), "\"Auto\"");
        // goimports' `-local` is gopls' `local`; its other arguments
        // (`-format-only`, `-srcdir`) have no setting to go to.
        assert_eq!(row.params_key, Some("go.imports.params"));
        assert_eq!(
            row.server_params(&["-format-only", "-local", "example.com/x,corp"]),
            [("local", "example.com/x,corp".to_string())]
        );
        assert_eq!(
            row.server_params(&["--local=a", "-local=b"]),
            [("local", "b".to_string())]
        );
        assert!(row.server_params(&["-local"]).is_empty());
        assert!(row.server_params(&["-localx", "y"]).is_empty());
        assert!(prettier.server_params(&["-local", "x"]).is_empty());
        assert!(matches!(
            row.runs,
            Runs::Server {
                server: "gopls",
                kind: "source.organizeImports"
            }
        ));
    }

    #[test]
    fn the_rows_run_in_webstorms_order_and_name_real_servers() {
        let ids: Vec<&str> = FORMATTERS.iter().map(|f| f.id).collect();
        // The C# and F# pack's CSharpier after the web pack's three.
        // Go's imports (gopls' code action) after it.
        assert_eq!(
            ids,
            ["stylelint", "eslint", "prettier", "csharpier", "goimports"]
        );
        for row in FORMATTERS {
            if let Runs::Server { server, .. } = row.runs {
                assert!(crate::server(server).is_some(), "{}", row.id);
            }
        }
        // One tool a language stands in for the server's formatter:
        // Prettier for the web's, CSharpier for C#.
        let standing: Vec<&str> = FORMATTERS
            .iter()
            .filter(|f| f.reformats)
            .map(|f| f.id)
            .collect();
        assert_eq!(standing, ["prettier", "csharpier"]);
        let csharpier = formatter("csharpier").unwrap();
        let cli = csharpier.cli().unwrap();
        assert_eq!(
            (cli.source, cli.environment, cli.range),
            (Source::DotnetTool, Some("dotnet"), None)
        );
        assert!(csharpier.mode_key.starts_with("weep."));
        assert_eq!(
            formatter("prettier").unwrap().cli().unwrap().source,
            Source::Npm
        );
        assert!(formatter("prettier")
            .unwrap()
            .cli()
            .unwrap()
            .range
            .is_some());
    }
}
