//! The Java and Kotlin pack's rung 5 (`docs/java.md`, "Rung 5: build"):
//! Maven for the common tools, free of gpui, as `weep-gomod` is for Go's
//! modules; and Maven Central, which Gradle's help (`weep-gradle`) asks
//! too.
//!
//! - [`xml`]: a small tolerant XML reader with char ranges.
//! - [`pom`]: a `pom.xml` as read: coordinates, modules, profiles,
//!   repositories, properties.
//! - [`mod@project`]: a reactor as a `weep_cargo::build::Project`: modules,
//!   the lifecycle's phases, the plugins' goals the file names,
//!   dependencies, profiles as check boxes; the `mvn` rows a click starts.
//! - [`program`]: which program a row starts, `weep_run::jvm::program`'s one
//!   rule (the wrapper only once its distribution is downloaded).
//! - [`central`]: Maven Central's `maven-metadata.xml`, Maven's version
//!   order, the rules that keep a coordinate from being asked.
//! - [`help`]: `pom.xml` help behind `weep_crates::Helper`, and the part
//!   Gradle's help shares, behind `weep.maven.registryLookups`.
//!
//! [`build_tool`] is how the app finds it by the name the language table
//! gives (`maven`, on Java's and Kotlin's rows after Gradle).

pub mod central;
pub mod help;
pub mod pom;
pub mod program;
pub mod project;
pub mod xml;

pub use help::PomHelp;

use std::borrow::Cow;
use std::sync::{Arc, LazyLock};
use weep_cargo::{BuildTool, Loader};

/// Maven as a build tool of the common tool: no machine-read messages but
/// the compilers' and Maven's own text lines ([`TEXT_LINES`]); coverage
/// through JaCoCo (rung 3's coverer); no places in `pom.xml`'s text.
pub const MAVEN: BuildTool = BuildTool {
    id: Cow::Borrowed("maven"),
    words: project::WORDS,
    loader: Loader::Native(project::load),
    with_messages: |_| None,
    // JaCoCo through Maven (`weep_run::testing::jacoco`, rung 3; since the join).
    coverage: Some(weep_run::testing::jacoco::MAVEN_COVERER),
    places: None,
    text_lines: Some(TEXT_LINES),
};

/// What a Maven build prints of its findings (Maven 3.9.12 with the
/// compiler plugin 3.13.0 and `javac` 21, checked): `[ERROR] /…/A.java:
/// [4,13] message`, `[WARNING] …` for a warning; a POM Maven cannot read,
/// `[FATAL] Non-parseable POM /…/pom.xml: message @ line 5, column 37`;
/// Kotlin's compiler plugin's lines as `kotlinc` prints them. Read from
/// every step of `mvn` and `mvnw`.
pub const TEXT_LINES: weep_cargo::build::TextLines = weep_cargo::build::TextLines {
    source: "maven",
    prefixes: &[
        "[ERROR] Non-parseable POM ",
        "[FATAL] Non-parseable POM ",
        "[ERROR] ",
        "[WARNING] ",
        "[WARN] ",
    ],
    extensions: &["java", "kt", "xml"],
    reads: |program, args| matches!(weep_run::jvm::tool_name(program, args), "mvn" | "mvnw"),
};

/// The manifest help of the build tool with this name, of this crate's
/// (`maven`), beside `weep_crates::help` and the other crates'.
pub fn manifest_help(build_tool: &str) -> Option<Arc<weep_crates::Help>> {
    static HELPS: LazyLock<[Arc<weep_crates::Help>; 1]> = LazyLock::new(|| [Arc::new(help::HELP)]);
    HELPS.iter().find(|h| h.build_tool == build_tool).cloned()
}

/// The build tools this crate has.
pub fn build_tools() -> &'static [Arc<BuildTool>] {
    static TOOLS: LazyLock<[Arc<BuildTool>; 1]> = LazyLock::new(|| [Arc::new(MAVEN)]);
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
        let tool = build_tool("maven").unwrap();
        assert_eq!(tool.words.name, "Maven");
        assert!(tool.coverage.is_some() && tool.places.is_none());
        let lines = tool.text_lines.unwrap();
        let args = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert!((lines.reads)("/w/mvnw", &args(&["compile"])));
        assert!((lines.reads)("mvn.cmd", &args(&[])));
        assert!(!(lines.reads)("gradle", &args(&["build"])));
        let d = lines
            .read(
                "[ERROR] /w/A.java:[4,13] cannot find symbol",
                Path::new("/w"),
            )
            .unwrap();
        assert_eq!(d.message, "cannot find symbol");
        // Windows: Maven writes the drive after a slash (`/C:/w/A.java`);
        // the file is read with its drive, as the system writes it.
        #[cfg(windows)]
        {
            let d = lines
                .read(
                    "[ERROR] /C:/w/src/A.java:[4,13] cannot find symbol",
                    Path::new(r"D:\elsewhere"),
                )
                .unwrap();
            assert_eq!(d.spans[0].file_name, r"C:\w\src\A.java");
            assert_eq!((d.spans[0].line_start, d.spans[0].column_start), (4, 13));
            // javac's own line, as Gradle's and `java A.java`'s runs print it.
            let javac = weep_run::jvm::JAVAC_LINES
                .read(
                    r"C:\w\src\A.java:5: error: incompatible types",
                    Path::new(r"D:\elsewhere"),
                )
                .unwrap();
            assert_eq!(javac.spans[0].file_name, r"C:\w\src\A.java");
            assert_eq!(javac.spans[0].line_start, 5);
        }
        assert!(build_tool("gradle").is_none());
        assert!(weep_cargo::build_tool("maven").is_none());
        let help = manifest_help("maven").unwrap();
        assert_eq!(help.lookups_key, "weep.maven.registryLookups");
        assert_eq!(help.cache, "maven-central");
        assert!(manifest_help("gradle").is_none());
    }
}
