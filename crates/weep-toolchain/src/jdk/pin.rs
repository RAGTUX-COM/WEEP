//! What a workspace's files ask of the JDK, read as text (decision 7,
//! `docs/java.md`): a version manager's file in the workspace's folder or
//! one above it (`.sdkmanrc`, `.tool-versions`, `.java-version`, the
//! nearest folder first and in that order within one), else the root's
//! build file (Gradle's toolchain, Maven's `maven.compiler.release`).
//! IntelliJ IDEA reads the first two (read); `.java-version` is jenv's
//! (and mise's); the build files say the release the code is compiled
//! for, which the JDK must meet.

use super::JavaVersion;
use std::path::Path;

/// The version manager whose install folders a pin's name is looked for
/// in ([`super::Parent::manager`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    /// SDKMAN (`.sdkmanrc`; `~/.sdkman/candidates/java/<name>`).
    Sdkman,
    /// asdf and mise (`.tool-versions`; `installs/java/<name>`).
    Asdf,
    /// jenv (`.java-version`; `~/.jenv/versions/<name>`).
    Jenv,
}

/// What [`Want::AtLeast`] says after its release.
pub const OR_LATER: &str = " or later";

/// What a pin asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Want {
    /// A version manager's name for a JDK (`21.0.2-tem`,
    /// `temurin-21.0.2+13.0.LTS`, `openjdk64-17.0.2`, `21`): the install of
    /// that name, else a JDK whose version starts with the name's version.
    Named {
        manager: Manager,
        name: String,
        version: Option<JavaVersion>,
    },
    /// A JDK of this feature release exactly (Gradle's toolchain, which
    /// compiles with that release's own JDK).
    Feature(u64),
    /// A JDK of this release or later (Maven's `--release`, which any
    /// later `javac` compiles for).
    AtLeast(u64),
}

impl std::fmt::Display for Want {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Want::Named { name, .. } => f.write_str(name),
            Want::Feature(major) => write!(f, "{major}"),
            Want::AtLeast(major) => write!(f, "{major}{OR_LATER}"),
        }
    }
}

/// A workspace's pin: what it asks for and the file that says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    pub want: Want,
    /// The file's name (`.sdkmanrc`, `build.gradle.kts`, `pom.xml`).
    pub file: String,
}

/// The version in a version manager's name: the first run that starts with
/// a digit, from the start or after a `-` (`21.0.2-tem` is 21.0.2,
/// `temurin-21.0.2+13.0.LTS` 21.0.2, `openjdk64-17.0.2` 17.0.2,
/// `zulu-21.30.15` 21.30.15).
pub fn version_in_name(name: &str) -> Option<JavaVersion> {
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        return JavaVersion::parse(name);
    }
    name.split('-')
        .skip(1)
        .find(|part| part.starts_with(|c: char| c.is_ascii_digit()))
        .and_then(JavaVersion::parse)
}

fn named(manager: Manager, name: &str) -> Option<Want> {
    let name = name.trim();
    if name.is_empty() || matches!(name, "system" | "latest") {
        return None;
    }
    Some(Want::Named {
        manager,
        name: name.to_string(),
        version: version_in_name(name),
    })
}

/// `.sdkmanrc`'s `java=` line.
pub fn in_sdkmanrc(text: &str) -> Option<Want> {
    text.lines().find_map(|line| {
        let line = line.split('#').next().unwrap_or("").trim();
        let (key, value) = line.split_once('=')?;
        (key.trim() == "java").then(|| named(Manager::Sdkman, value))?
    })
}

/// `.tool-versions`' `java` line, its first version (the rest are asdf's
/// fallbacks).
pub fn in_tool_versions(text: &str) -> Option<Want> {
    text.lines().find_map(|line| {
        let line = line.split('#').next().unwrap_or("");
        let mut words = line.split_whitespace();
        (words.next()? == "java").then(|| named(Manager::Asdf, words.next()?))?
    })
}

/// `.java-version`'s first line.
pub fn in_java_version(text: &str) -> Option<Want> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    named(Manager::Jenv, line)
}

/// The number at the start of `text` after spaces and a quote
/// (`17)`, `"21")`).
fn number_at(text: &str) -> Option<u64> {
    let text = text.trim_start().trim_start_matches(['"', '\'']);
    let digits = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    text[..digits].parse().ok()
}

/// A Gradle build script's toolchain release: `JavaLanguageVersion.of(N)`
/// (Groovy's and Kotlin's DSL, in `java { toolchain { ... } }` or
/// Kotlin's `jvmToolchain { ... }`) or Kotlin's `jvmToolchain(N)`. Lines
/// commented out with `//` are passed over.
pub fn in_gradle(text: &str) -> Option<Want> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .find_map(|line| {
            ["JavaLanguageVersion.of(", "jvmToolchain("]
                .iter()
                .find_map(|call| {
                    let (_, rest) = line.split_once(call)?;
                    number_at(rest)
                })
        })
        .map(Want::Feature)
}

/// The text between `<name>` and `</name>` in an XML text, trimmed.
fn element<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    Some(text[start..end].trim())
}

/// A `pom.xml`'s `maven.compiler.release` property, one `${property}` of
/// the same file followed (`${java.version}`).
pub fn in_pom(text: &str) -> Option<Want> {
    let mut value = element(text, "maven.compiler.release")?;
    if let Some(name) = value.strip_prefix("${").and_then(|v| v.strip_suffix('}')) {
        value = element(text, name)?;
    }
    let version = JavaVersion::parse(value)?;
    Some(Want::AtLeast(version.major()))
}

/// The pin of the workspace at `root` ([`self`]): `None` where no file
/// names a JDK.
pub fn pinned(root: &Path) -> Option<Pin> {
    type Reader = fn(&str) -> Option<Want>;
    let managers: [(&str, Reader); 3] = [
        (".sdkmanrc", in_sdkmanrc),
        (".tool-versions", in_tool_versions),
        (".java-version", in_java_version),
    ];
    let builds: [(&str, Reader); 3] = [
        ("build.gradle.kts", in_gradle),
        ("build.gradle", in_gradle),
        ("pom.xml", in_pom),
    ];
    let read = |dir: &Path, (file, reader): &(&str, Reader)| {
        let text = std::fs::read_to_string(dir.join(file)).ok()?;
        reader(&text).map(|want| Pin {
            want,
            file: file.to_string(),
        })
    };
    root.ancestors()
        .find_map(|dir| managers.iter().find_map(|m| read(dir, m)))
        .or_else(|| builds.iter().find_map(|b| read(root, b)))
}
