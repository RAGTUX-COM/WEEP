//! The Java and Kotlin pack's rung 5 (`docs/java.md`, "Rung 5: build"):
//! Gradle for the common tools, free of gpui, as `weep-gomod` is for Go's
//! modules.
//!
//! - [`lex`]: Gradle's scripts (Groovy's and Kotlin's) as tokens.
//! - [`script`]: a settings script's projects, a build script's plugins,
//!   dependencies and repositories, read as text.
//! - [`catalog`][]: `gradle/libs.versions.toml`.
//! - [`tasks`]: how tasks are listed (the plugins' until the user asks
//!   Gradle, then Gradle's own through WEEP's init script).
//! - [`mod@project`]: a build as a `weep_cargo::build::Project`: projects,
//!   tasks, dependencies; the rows a click starts; the wrapper first.
//! - [`help`]: help in build scripts and catalogs behind
//!   `weep_crates::Helper`, over Maven Central (`weep-maven`'s), behind
//!   `weep.maven.registryLookups`.
//!
//! [`build_tool`] is how the app finds it by the name the language table
//! gives (`gradle`, on Java's and Kotlin's rows before Maven).

pub mod catalog;
pub mod help;
pub mod lex;
pub mod project;
pub mod script;
pub mod tasks;

pub use help::GradleHelp;

use std::borrow::Cow;
use std::sync::{Arc, LazyLock};
use weep_cargo::{BuildTool, Loader};

/// Gradle as a build tool of the common tool: no machine-read messages
/// but the compilers' text lines ([`TEXT_LINES`]); no coverage of its own
/// here (JaCoCo is rung 3's); no places in a script's text.
pub const GRADLE: BuildTool = BuildTool {
    id: Cow::Borrowed("gradle"),
    words: project::WORDS,
    loader: Loader::Native(project::load),
    with_messages: |_| None,
    coverage: None,
    places: None,
    text_lines: Some(TEXT_LINES),
};

/// What a Gradle build prints of its findings (Gradle 8.14.4, `javac` 21,
/// Kotlin's compiler under Gradle, checked): `javac`'s `/…/A.java:5:
/// error: message` and `warning: …`; Kotlin's `e: file:///…/A.kt:3:5
/// message` and `w: …`, a Kotlin build script's `e: file:///…/
/// build.gradle.kts:2:1: message`. Gradle's own failure ("* Where: Build
/// file '…' line: 2", its message lines below) spans several lines and is
/// left to the run's output. Read from every step of `gradle` and
/// `gradlew`.
pub const TEXT_LINES: weep_cargo::build::TextLines = weep_cargo::build::TextLines {
    source: "gradle",
    prefixes: &["e: ", "w: "],
    extensions: &["java", "kt", "kts", "groovy", "gradle"],
    reads: |program, _| {
        let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
        let name = name
            .strip_suffix(".bat")
            .or_else(|| name.strip_suffix(".exe"))
            .unwrap_or(name);
        matches!(name, "gradle" | "gradlew")
    },
};

/// The manifest help of the build tool with this name, of this crate's
/// (`gradle`), beside `weep_crates::help` and the other crates'.
pub fn manifest_help(build_tool: &str) -> Option<Arc<weep_crates::Help>> {
    static HELPS: LazyLock<[Arc<weep_crates::Help>; 1]> = LazyLock::new(|| [Arc::new(help::HELP)]);
    HELPS.iter().find(|h| h.build_tool == build_tool).cloned()
}

/// The build tools this crate has.
pub fn build_tools() -> &'static [Arc<BuildTool>] {
    static TOOLS: LazyLock<[Arc<BuildTool>; 1]> = LazyLock::new(|| [Arc::new(GRADLE)]);
    &*TOOLS
}

/// The build tool with this name, of this crate's.
pub fn build_tool(id: &str) -> Option<Arc<BuildTool>> {
    build_tools().iter().find(|t| t.id == id).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_tables_name_finds_the_build_tool_and_its_help() {
        let tool = build_tool("gradle").unwrap();
        assert_eq!(tool.words.name, "Gradle");
        let lines = tool.text_lines.unwrap();
        let args = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert!((lines.reads)("/w/gradlew", &args(&[":app:build"])));
        assert!((lines.reads)("gradle.bat", &args(&[])));
        assert!(!(lines.reads)("mvn", &args(&["compile"])));
        let d = lines
            .read(
                "w: file:///w/A.kt:4:9 Variable 'y' is never used",
                Path::new("/w"),
            )
            .unwrap();
        assert_eq!(d.level, weep_cargo::messages::Level::Warning);
        assert!(build_tool("maven").is_none());
        let help = manifest_help("gradle").unwrap();
        // One key and one cache for both build tools (decision 8).
        let maven = weep_maven::manifest_help("maven").unwrap();
        assert_eq!(
            (help.lookups_key, help.cache),
            (maven.lookups_key, maven.cache)
        );
        assert!(manifest_help("maven").is_none());
    }
}
