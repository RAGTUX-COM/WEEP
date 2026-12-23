//! The JDK chosen for a workspace, told to a Java language server
//! (decision 7, `docs/java.md` "Rung 2: the JDK").
//!
//! - **Its settings** ([`settings`]): values at pointers into the server's
//!   `java` section, VS Code's Java settings, which Eclipse JDT LS reads:
//!   `configuration.runtimes` (the chosen JDK as the default runtime, under
//!   its execution environment's name, `JavaSE-21`), `import.gradle.java.home`
//!   (the JDK a Gradle import runs Gradle on) and, for a Gradle project
//!   with no wrapper, `import.gradle.home` (the Gradle on `PATH`, so the
//!   import runs it rather than fetching one of Buildship's choice: rung
//!   1's by-hand `weep.jdtls.import.gradle.home`). Each is the user's own
//!   to set instead; the caller lays a value only where the settings have
//!   none.
//! - **Its own JVM** ([`environment`]): JDT LS runs on Java 21 or later
//!   (its launcher refuses an older `JAVA_HOME`). Where the JDK it would
//!   run on is older than that, the server's `JAVA_HOME` is the newest JDK
//!   found that can run it; the project's JDK still reaches it as its
//!   runtime.
//! - **Nothing chosen** (the owner's decision of 2026-12-22, `docs/java.md`
//!   point 10, after the .NET SDK's precedent: its servers keep the
//!   install of the `dotnet` on `PATH`): the server is told no JDK and
//!   finds its own from the environment, the one a shell's `java` is
//!   (`JAVA_HOME`'s, else `PATH`'s: [`environment_jdk`]). Only where that
//!   one cannot run the server (older than 21, or none) is the server
//!   moved onto the newest JDK found, and then the environment's JDK, if
//!   any, is told as its runtime and Gradle's JDK, so the project still
//!   builds against what a shell would see ([`server_jdk`]).

use super::{version_of, Toolchain};
use serde_json::{json, Value};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The oldest Java a Java language server runs on (JDT LS 1.58: 21).
pub const SERVER_JAVA: u64 = 21;

/// The name of a release's execution environment, as JDT LS and Eclipse
/// name runtimes: `JavaSE-1.8` up to 8, `JavaSE-21` from 9.
pub fn execution_environment(major: u64) -> String {
    if major <= 8 {
        format!("JavaSE-1.{major}")
    } else {
        format!("JavaSE-{major}")
    }
}

/// [`settings`] for a given JDK and a project's folder, with the `PATH`
/// Gradle is looked for on.
pub fn settings_for(
    jdk: Option<&Toolchain>,
    root: &Path,
    path: Option<&OsStr>,
) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    if let Some(home) = jdk.and_then(|t| t.home.as_ref()) {
        let home = home.display().to_string();
        if let Some(version) = jdk.and_then(version_of) {
            out.push((
                "/configuration/runtimes".to_string(),
                json!([{
                    "name": execution_environment(version.major()),
                    "path": home,
                    "default": true,
                }]),
            ));
        }
        out.push(("/import/gradle/java/home".to_string(), json!(home)));
    }
    if let Some(gradle) = gradle_home(root, path) {
        out.push((
            "/import/gradle/home".to_string(),
            json!(gradle.display().to_string()),
        ));
    }
    out
}

/// What a Java language server at a workspace is given of the JDKs
/// ([`server_jdk`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerJdk {
    /// The JDK told as the server's runtime and Gradle's ([`settings_for`]):
    /// the chosen one; with nothing chosen, the environment's only where
    /// the server was moved off it.
    pub told: Option<Toolchain>,
    /// The server's own `JAVA_HOME`, where the JDK it would run on cannot
    /// run it ([`server_home`]).
    pub home: Option<PathBuf>,
}

/// The JDK a shell's `java` is, among `found` (discovery's toolchains):
/// `JAVA_HOME`'s where it is set (none when it names no home), else
/// `PATH`'s. A launcher reads them in this order.
pub fn environment_jdk(found: &[Toolchain], java_home_set: bool) -> Option<&Toolchain> {
    let source = if java_home_set { "JAVA_HOME" } else { "PATH" };
    found.iter().find(|t| t.source == source)
}

/// What a Java language server is given (the module's doc) under the JDK
/// `chosen` for its workspace, or none, with the JDKs `found` and whether
/// the environment sets `JAVA_HOME`.
pub fn server_jdk(
    chosen: Option<&Toolchain>,
    found: &[Toolchain],
    java_home_set: bool,
) -> ServerJdk {
    match chosen {
        Some(chosen) => ServerJdk {
            told: Some(chosen.clone()),
            home: server_home(Some(chosen), found),
        },
        None => {
            let own = environment_jdk(found, java_home_set);
            let home = server_home(own, found);
            ServerJdk {
                told: home.as_ref().and(own).cloned(),
                home,
            }
        }
    }
}

/// [`server_jdk`] for a server started in `dir`, from the JDK chosen
/// there and this machine's JDKs. Discovery runs (files alone) unless a
/// JDK is chosen that runs the server.
fn server_jdk_at(dir: &Path) -> ServerJdk {
    let chosen = crate::active_of(super::ID, dir);
    let runs = chosen
        .as_ref()
        .and_then(version_of)
        .is_some_and(|v| v.major() >= SERVER_JAVA);
    if runs {
        return ServerJdk {
            told: chosen,
            home: None,
        };
    }
    let found = super::discover(dir);
    let java_home_set = std::env::var_os("JAVA_HOME").is_some_and(|v| !v.is_empty());
    server_jdk(chosen.as_ref(), &found.toolchains, java_home_set)
}

/// What the JDK chosen for `dir` gives a Java language server's settings
/// started there (the module's doc): pointers into its section and their
/// values. With nothing chosen, Gradle's home alone, unless the server
/// had to be moved off the environment's JDK ([`server_jdk`]).
pub fn settings(dir: &Path) -> Vec<(String, Value)> {
    let jdk = server_jdk_at(dir);
    settings_for(jdk.told.as_ref(), dir, std::env::var_os("PATH").as_deref())
}

/// The variables of a Java language server's process started in `dir`,
/// over the chosen JDK's (or, with none chosen, over the environment's):
/// `JAVA_HOME` the newest JDK found that runs the server where the one it
/// would run on is older than [`SERVER_JAVA`] or missing; nothing
/// otherwise.
pub fn environment(dir: &Path) -> Vec<(String, Option<String>)> {
    server_jdk_at(dir)
        .home
        .map(|home| vec![("JAVA_HOME".to_string(), Some(home.display().to_string()))])
        .unwrap_or_default()
}

/// The home a server runs on when the JDK it would run on, `runs_on`,
/// cannot run it: the newest found of [`SERVER_JAVA`] or later, where
/// `runs_on` is older (its version known) or there is none. `None` where
/// `runs_on` runs it, or nothing found does.
pub fn server_home(runs_on: Option<&Toolchain>, found: &[Toolchain]) -> Option<PathBuf> {
    let cannot = match runs_on {
        Some(t) => version_of(t).is_some_and(|v| v.major() < SERVER_JAVA),
        None => true,
    };
    if !cannot {
        return None;
    }
    found
        .iter()
        .filter(|t| version_of(t).is_some_and(|v| v.major() >= SERVER_JAVA))
        .max_by(|a, b| version_of(a).cmp(&version_of(b)))
        .and_then(|t| t.home.clone())
}

// ---- Gradle's home ----------------------------------------------------------------

/// Whether `dir` is a Gradle distribution's home: its `lib` holds the
/// launcher (`gradle-launcher-<version>.jar`).
pub fn is_gradle_home(dir: &Path) -> bool {
    std::fs::read_dir(dir.join("lib"))
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("gradle-launcher-") && name.ends_with(".jar")
        })
}

/// The home of a `gradle` program: the folder above its `bin`, links
/// followed, or a folder below that one where a package keeps the
/// distribution (nixpkgs' and Homebrew's `libexec`, nixpkgs'
/// `libexec/gradle`).
pub fn gradle_home_of(gradle: &Path) -> Option<PathBuf> {
    let real = super::real_path(gradle)?;
    let top = real.parent()?.parent()?;
    [
        top.to_path_buf(),
        top.join("libexec"),
        top.join("libexec").join("gradle"),
    ]
    .into_iter()
    .find(|d| is_gradle_home(d))
}

/// The Gradle a Gradle project at `root` with no wrapper is imported with:
/// `GRADLE_HOME` where it is one, else the `gradle` on `path`'s; `None`
/// for a project with a wrapper (the import runs the wrapper's) or with no
/// Gradle build file. Files alone: nothing runs.
pub fn gradle_home(root: &Path, path: Option<&OsStr>) -> Option<PathBuf> {
    let named = std::env::var_os("GRADLE_HOME").filter(|v| !v.is_empty());
    gradle_home_in(root, named.map(PathBuf::from), path)
}

/// [`gradle_home`] with `GRADLE_HOME`'s value given.
pub(crate) fn gradle_home_in(
    root: &Path,
    named: Option<PathBuf>,
    path: Option<&OsStr>,
) -> Option<PathBuf> {
    let gradle = [
        "settings.gradle",
        "settings.gradle.kts",
        "build.gradle",
        "build.gradle.kts",
    ]
    .iter()
    .any(|f| root.join(f).is_file());
    let wrapper = root
        .join("gradle")
        .join("wrapper")
        .join("gradle-wrapper.properties")
        .is_file();
    if !gradle || wrapper {
        return None;
    }
    named
        .filter(|d| is_gradle_home(d))
        .or_else(|| crate::find_on("gradle", path).and_then(|g| gradle_home_of(&g)))
}
