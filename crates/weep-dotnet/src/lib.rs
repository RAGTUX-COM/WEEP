//! Solutions and MSBuild project files for the common tools, free of
//! gpui (the C# and F# pack's rung 5, `docs/csharp.md`, "Rung 5: build"):
//!
//! - [`project`]: a folder's solutions (`.sln`, `.slnx`, `.slnf`) and
//!   project files (`.csproj`, `.fsproj`) as a
//!   `weep_cargo::build::Project`, read from the files alone.
//! - [`msbuild`]: an MSBuild file as written, with the chars of what the
//!   help edits.
//! - [`messages`]: MSBuild's lines as the Problems tool's findings.
//! - [`nuget`], [`registry`], [`help`]: package help in a project file
//!   behind `weep_crates::Helper`, on nuget.org's V3 API, only with the
//!   user's `weep.nuget.registryLookups`.
//! - [`cover`]: `dotnet test` under coverlet's collector for the Coverage
//!   tool.
//!
//! The rows a node starts and the solution files' reader are
//! `weep_run::dotnet`'s (`build_line`, `solution`), with the switch that
//! keeps MSBuild's NuGet SDK resolver off the network (`sdks`).

pub mod cover;
pub mod help;
pub mod messages;
pub mod msbuild;
pub mod nuget;
pub mod project;
pub mod registry;

pub use help::NugetHelp;

use std::borrow::Cow;
use std::sync::{Arc, LazyLock};
use weep_cargo::{BuildTool, Loader};

/// .NET's solutions and projects as a build tool of the common tool: no
/// machine-read messages, MSBuild's lines read as text ([`messages`],
/// through the app's `pack::text_messages`, their form being none of
/// `TextLines`'); coverage through coverlet ([`cover::COVERER`]); no
/// places in a project file's text.
pub const DOTNET: BuildTool = BuildTool {
    id: Cow::Borrowed("dotnet"),
    words: project::WORDS,
    loader: Loader::Native(project::load),
    with_messages: |_| None,
    coverage: Some(cover::COVERER),
    places: None,
    text_lines: None,
};

/// The manifest help of the build tool with this name, of this crate's
/// (`dotnet`, the name the project files' row gives its build tool).
pub fn manifest_help(build_tool: &str) -> Option<Arc<weep_crates::Help>> {
    static HELPS: LazyLock<[Arc<weep_crates::Help>; 1]> = LazyLock::new(|| [Arc::new(help::HELP)]);
    HELPS.iter().find(|h| h.build_tool == build_tool).cloned()
}

/// The build tools this crate has.
pub fn build_tools() -> &'static [Arc<BuildTool>] {
    static TOOLS: LazyLock<[Arc<BuildTool>; 1]> = LazyLock::new(|| [Arc::new(DOTNET)]);
    &*TOOLS
}

/// The build tool with this name, of this crate's.
pub fn build_tool(id: &str) -> Option<Arc<BuildTool>> {
    build_tools().iter().find(|t| t.id == id).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_name_finds_the_build_tool_and_the_help() {
        let tool = build_tool("dotnet").unwrap();
        assert_eq!(tool.words.name, ".NET");
        assert!(tool.coverage.is_some() && tool.places.is_none() && tool.text_lines.is_none());
        assert!((tool.with_messages)(&["build".to_string()]).is_none());
        assert!(build_tool("gomod").is_none());
        assert!(weep_cargo::build_tool("dotnet").is_none());
        let help = manifest_help("dotnet").unwrap();
        assert_eq!(help.lookups_key, "weep.nuget.registryLookups");
        assert_eq!(help.cache, "nuget");
        assert!(manifest_help("npm").is_none());
        assert!(weep_crates::help("dotnet").is_none());
    }
}
