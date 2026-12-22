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
//!   (its launcher refuses an older `JAVA_HOME`). Under a chosen JDK older
//!   than that, the server's `JAVA_HOME` is the newest JDK found that can
//!   run it; the project's JDK still reaches it as its runtime.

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

/// What the JDK chosen for `dir` gives a Java language server's settings
/// started there (the module's doc): pointers into its section and their
/// values.
pub fn settings(dir: &Path) -> Vec<(String, Value)> {
    let jdk = crate::active_of(super::ID, dir);
    settings_for(jdk.as_ref(), dir, std::env::var_os("PATH").as_deref())
}

/// The variables of a Java language server's process started in `dir`,
/// over the chosen JDK's: `JAVA_HOME` the newest JDK found that runs the
/// server where the chosen one is older than [`SERVER_JAVA`] (its version
/// known); nothing otherwise.
pub fn environment(dir: &Path) -> Vec<(String, Option<String>)> {
    let Some(chosen) = crate::active_of(super::ID, dir) else {
        return Vec::new();
    };
    let found = super::discover(dir);
    server_home(&chosen, &found.toolchains)
        .map(|home| vec![("JAVA_HOME".to_string(), Some(home.display().to_string()))])
        .unwrap_or_default()
}

/// The home a server runs on under `chosen`, when not the chosen one's.
pub fn server_home(chosen: &Toolchain, found: &[Toolchain]) -> Option<PathBuf> {
    let old = version_of(chosen).is_some_and(|v| v.major() < SERVER_JAVA);
    if !old {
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
    let real = std::fs::canonicalize(gradle).ok()?;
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
    std::env::var_os("GRADLE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|d| is_gradle_home(d))
        .or_else(|| crate::find_on("gradle", path).and_then(|g| gradle_home_of(&g)))
}
