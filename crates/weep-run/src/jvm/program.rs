//! Which program a Gradle or Maven line starts: **the one rule**, for a
//! run, a test run, a debug session's build and the build tools' rows
//! (`docs/java.md`, "The join").
//!
//! **The wrapper only once its distribution is downloaded**: the
//! project's own `gradlew` or `mvnw` is the program when the distribution
//! its `distributionUrl` names is already in the wrapper's folder
//! (`$GRADLE_USER_HOME/wrapper/dists`, `$MAVEN_USER_HOME/wrapper/dists`);
//! else the build tool found on this machine (Maven: Fleet's `maven.home`,
//! then `mvn` on `PATH`; Gradle: `gradle` on `PATH`); else the wrapper all
//! the same, which downloads its distribution on the user's click
//! (decision 10: what a click starts runs as the user's own shell would),
//! the build tool's tree naming the download's host before the click. So
//! no click fetches a Gradle or a Maven where one is installed. A wrapper
//! is the project's script and is never started by WEEP itself: nothing
//! here runs anything.
//!
//! Every such program then starts through the workspace's resolver
//! (`weep_toolchain::command`), which gives it the chosen JDK as
//! `JAVA_HOME` and first on `PATH`.
//!
//! Fleet's `maven.home` and `maven.user.settings` reach the lines WEEP
//! composes from a row (`super::row_line`) through [`set_maven`], which
//! the app calls with a workspace's settings; the build tool's tree hands
//! them itself.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The program `name` (`mvn`, `gradle`) on `PATH`, the platform's
/// extensions tried on Windows.
pub fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts: &[&str] = if cfg!(windows) {
        &[".cmd", ".bat", ".exe", ""]
    } else {
        &[""]
    };
    std::env::split_paths(&path)
        .flat_map(|dir| exts.iter().map(move |e| dir.join(format!("{name}{e}"))))
        .find(|p| p.is_file())
}

/// The user's home folder (`HOME`, else `USERPROFILE`), as the wrappers'
/// scripts find it. WEEP never moves it: a JVM's own `user.home` is the
/// account's, which the wrappers' shell scripts do not read.
///
/// On Windows `USERPROFILE` comes first: the wrappers' `.bat`/`.cmd` scripts
/// and the JVM's `user.home` read the profile, and a `HOME` there is often
/// a Unix shell's (Git Bash, MSYS2, Cygwin), another folder.
pub fn home_dir() -> Option<PathBuf> {
    let (first, second) = if cfg!(windows) {
        ("USERPROFILE", "HOME")
    } else {
        ("HOME", "USERPROFILE")
    };
    std::env::var_os(first)
        .or_else(|| std::env::var_os(second))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// WEEP's cache folder: `weep` under `%LOCALAPPDATA%` on Windows,
/// `~/Library/Caches` on macOS, else `$XDG_CACHE_HOME` or `~/.cache`
/// (as the app's manifest help finds it).
pub fn cache_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(home_dir)?
    } else if cfg!(target_os = "macos") {
        home_dir()?.join("Library").join("Caches")
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| home_dir().map(|h| h.join(".cache")))?
    };
    Some(base.join("weep"))
}

/// A Java `.properties` file's value of `key` (`distributionUrl`), its
/// escapes (`https\://`) read.
pub fn property(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let line = line.trim_start();
        if line.starts_with(['#', '!']) {
            return None;
        }
        let at = line.find(['=', ':'])?;
        let (k, v) = (line[..at].trim(), line[at + 1..].trim());
        (k == key).then(|| {
            v.replace("\\:", ":")
                .replace("\\=", "=")
                .replace("\\\\", "\\")
        })
    })
}

/// A URL's host (`services.gradle.org`).
pub fn host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?;
    Some(host.split(':').next().unwrap_or(host)).filter(|h| !h.is_empty())
}

/// The file name a distribution URL ends in, without `.zip`
/// (`apache-maven-3.9.9-bin`, `gradle-8.14.4-bin`).
pub fn distribution_name(url: &str) -> Option<String> {
    let last = url.trim_end_matches('/').rsplit('/').next()?;
    let name = last.strip_suffix(".zip").unwrap_or(last);
    (!name.is_empty()).then(|| name.to_string())
}

/// A program file in `dir` or a folder one or two below it (a wrapper's
/// downloaded distribution: `<hash>/bin/mvn`, `<hash>/gradle-8.14.4/bin/
/// gradle`). The first by name where several are.
pub fn installed_below(dir: &Path, program: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut found = Vec::new();
    for hash in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        let direct = hash.join("bin").join(program);
        if direct.is_file() {
            found.push(direct);
            continue;
        }
        for inner in std::fs::read_dir(&hash).into_iter().flatten().flatten() {
            let p = inner.path().join("bin").join(program);
            if p.is_file() {
                found.push(p);
            }
        }
    }
    found.sort();
    found.into_iter().next()
}

/// The program a line starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// What the row names: an absolute path, or `gradle` or `mvn` for
    /// `PATH`'s.
    pub program: String,
    pub how: How,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// The project's wrapper, its distribution downloaded.
    Wrapper,
    /// The project's wrapper, which downloads its distribution from this
    /// URL on the first click.
    WrapperDownloads(String),
    /// Fleet's `maven.home`.
    Home,
    /// The program on `PATH` (or, found nowhere, the bare name).
    Path,
}

impl Program {
    /// Whether the program is the project's wrapper script.
    pub fn is_wrapper(&self) -> bool {
        matches!(self.how, How::Wrapper | How::WrapperDownloads(_))
    }
}

/// Gradle's wrapper script in `root`.
pub fn gradle_wrapper(root: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "gradlew.bat"
    } else {
        "gradlew"
    };
    Some(root.join(name)).filter(|p| p.is_file())
}

/// The wrapper's distribution URL (`gradle/wrapper/gradle-wrapper.properties`).
pub fn gradle_wrapper_url(root: &Path) -> Option<String> {
    let text =
        std::fs::read_to_string(root.join("gradle/wrapper/gradle-wrapper.properties")).ok()?;
    property(&text, "distributionUrl")
}

/// Gradle's user home (`GRADLE_USER_HOME`, else `~/.gradle`).
pub fn gradle_user_home() -> Option<PathBuf> {
    std::env::var_os("GRADLE_USER_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home_dir().map(|h| h.join(".gradle")))
}

/// The wrapper's downloaded distribution's `gradle`, where it is
/// (`<user home>/wrapper/dists/<name>/<hash>/gradle-<v>/bin/gradle`).
pub fn gradle_wrapper_installed(url: &str, user_home: &Path) -> Option<PathBuf> {
    let name = distribution_name(url)?;
    let bin = if cfg!(windows) {
        "gradle.bat"
    } else {
        "gradle"
    };
    installed_below(&user_home.join("wrapper").join("dists").join(name), bin)
}

/// Gradle for the build whose root folder is `root`.
pub fn gradle(root: &Path) -> Program {
    gradle_with(
        root,
        gradle_user_home().as_deref(),
        on_path("gradle").is_some(),
    )
}

/// [`gradle`] with Gradle's user home and whether `gradle` is on `PATH`
/// given (tests).
pub fn gradle_with(root: &Path, user_home: Option<&Path>, on_path: bool) -> Program {
    let wrapper = gradle_wrapper(root);
    if let Some(w) = &wrapper {
        let installed = gradle_wrapper_url(root)
            .zip(user_home)
            .and_then(|(u, h)| gradle_wrapper_installed(&u, h));
        if installed.is_some() {
            return Program {
                program: w.display().to_string(),
                how: How::Wrapper,
            };
        }
    }
    if !on_path {
        if let Some(w) = wrapper {
            return Program {
                program: w.display().to_string(),
                how: How::WrapperDownloads(gradle_wrapper_url(root).unwrap_or_default()),
            };
        }
    }
    Program {
        program: "gradle".into(),
        how: How::Path,
    }
}

/// Maven's wrapper script in `root`.
pub fn maven_wrapper(root: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "mvnw.cmd" } else { "mvnw" };
    Some(root.join(name)).filter(|p| p.is_file())
}

/// The wrapper's distribution URL (`.mvn/wrapper/maven-wrapper.properties`).
pub fn maven_wrapper_url(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join(".mvn/wrapper/maven-wrapper.properties")).ok()?;
    property(&text, "distributionUrl")
}

/// The wrapper's downloaded distribution's `mvn`, where it is
/// (`$MAVEN_USER_HOME/wrapper/dists/<name>/<hash>/…`, `~/.m2` unless
/// `MAVEN_USER_HOME` says).
pub fn maven_wrapper_installed(url: &str, user_home: &Path) -> Option<PathBuf> {
    let name = distribution_name(url)?;
    let dists = user_home.join("wrapper").join("dists");
    let bare = name.strip_suffix("-bin").unwrap_or(&name).to_string();
    [name, bare]
        .iter()
        .find_map(|n| installed_below(&dists.join(n), "mvn"))
}

/// Maven's user home (`MAVEN_USER_HOME`, else `~/.m2`).
pub fn maven_user_home() -> Option<PathBuf> {
    std::env::var_os("MAVEN_USER_HOME")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join(".m2")))
}

/// Maven for a project in `root`, `home` being Fleet's `maven.home`.
pub fn maven(root: &Path, home: Option<&str>) -> Program {
    maven_with(
        root,
        home,
        maven_user_home().as_deref(),
        on_path("mvn").is_some(),
    )
}

/// [`maven`] with Maven's user home and whether `mvn` is on `PATH` given
/// (tests).
pub fn maven_with(
    root: &Path,
    home: Option<&str>,
    user_home: Option<&Path>,
    on_path: bool,
) -> Program {
    let wrapper = maven_wrapper(root);
    if let Some(w) = &wrapper {
        let installed = maven_wrapper_url(root)
            .as_deref()
            .zip(user_home)
            .and_then(|(u, h)| maven_wrapper_installed(u, h));
        if installed.is_some() {
            return Program {
                program: w.display().to_string(),
                how: How::Wrapper,
            };
        }
    }
    let bin = if cfg!(windows) { "mvn.cmd" } else { "mvn" };
    if let Some(h) = home.filter(|h| !h.is_empty()) {
        let p = Path::new(h).join("bin").join(bin);
        if p.is_file() {
            return Program {
                program: p.display().to_string(),
                how: How::Home,
            };
        }
    }
    if !on_path {
        if let Some(w) = wrapper {
            return Program {
                program: w.display().to_string(),
                how: How::WrapperDownloads(maven_wrapper_url(root).unwrap_or_default()),
            };
        }
    }
    Program {
        program: "mvn".into(),
        how: How::Path,
    }
}

/// The Gradle version a wrapper's distribution URL names (`8.14.4`, from
/// `gradle-8.14.4-bin.zip` or `-all.zip`).
pub fn gradle_wrapper_version(url: &str) -> Option<String> {
    let name = distribution_name(url)?;
    let v = name.strip_prefix("gradle-")?;
    let v = v
        .strip_suffix("-bin")
        .or_else(|| v.strip_suffix("-all"))
        .unwrap_or(v);
    (!v.is_empty()).then(|| v.to_string())
}

/// The Maven version a wrapper's distribution URL names (`3.9.9`, from
/// `apache-maven-3.9.9-bin.zip`).
pub fn maven_wrapper_version(url: &str) -> Option<String> {
    let name = distribution_name(url)?;
    let v = name.strip_prefix("apache-maven-")?;
    let v = v.strip_suffix("-bin").unwrap_or(v);
    (!v.is_empty()).then(|| v.to_string())
}

/// The two build tools the rule chooses a program for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Gradle,
    Maven,
}

impl Tool {
    /// Its name in WEEP's words.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Gradle => "Gradle",
            Tool::Maven => "Maven",
        }
    }

    /// The build tool's tree's action that runs the wrapper once, so that
    /// its distribution is downloaded (WEEP's words).
    pub fn download_label(self) -> &'static str {
        match self {
            Tool::Gradle => "Download the wrapper's Gradle",
            Tool::Maven => "Download the wrapper's Maven",
        }
    }

    /// The project's wrapper script in `root`.
    pub fn wrapper(self, root: &Path) -> Option<PathBuf> {
        match self {
            Tool::Gradle => gradle_wrapper(root),
            Tool::Maven => maven_wrapper(root),
        }
    }

    /// The version the wrapper in `root` asks for, read from its
    /// properties file (nothing is run).
    pub fn wrapper_version(self, root: &Path) -> Option<String> {
        match self {
            Tool::Gradle => gradle_wrapper_url(root).and_then(|u| gradle_wrapper_version(&u)),
            Tool::Maven => maven_wrapper_url(root).and_then(|u| maven_wrapper_version(&u)),
        }
    }
}

/// Whether the project in `root` has a wrapper whose distribution is not
/// downloaded, `chosen` being the rule's program for it: the wrapper's
/// script is there and the rule did not take it as [`How::Wrapper`]. While
/// so, the build tool's tree offers [`Tool::download_label`].
pub fn wrapper_not_downloaded(tool: Tool, chosen: &Program, root: &Path) -> bool {
    chosen.how != How::Wrapper && tool.wrapper(root).is_some()
}

/// What is said where the rule starts the machine's Gradle or Maven
/// (`PATH`'s, or Fleet's `maven.home`) although the project in `root` has
/// a wrapper whose distribution is not downloaded ([`passed_over_words`]);
/// `None` where it starts the wrapper, or the project has none. The
/// wanted version is read from the wrapper's properties file; `PATH`'s is
/// not known (no process is started to learn it), so it is not said.
pub fn passed_over(tool: Tool, chosen: &Program, root: &Path) -> Option<String> {
    if !matches!(chosen.how, How::Path | How::Home) {
        return None;
    }
    tool.wrapper(root)?;
    Some(passed_over_words(
        tool,
        chosen,
        tool.wrapper_version(root).as_deref(),
    ))
}

/// [`passed_over`]'s words: `gradle from PATH; this project's wrapper
/// asks for Gradle 8.7, not yet downloaded`, `mvn from maven.home
/// (/opt/maven/bin/mvn); …`; without a version `… this project's
/// wrapper's Gradle is not yet downloaded`.
pub fn passed_over_words(tool: Tool, chosen: &Program, wanted: Option<&str>) -> String {
    let used = match (tool, &chosen.how) {
        (Tool::Maven, How::Home) => format!("mvn from maven.home ({})", chosen.program),
        (Tool::Maven, _) => "mvn from PATH".to_string(),
        (Tool::Gradle, _) => "gradle from PATH".to_string(),
    };
    let name = tool.name();
    match wanted {
        Some(v) => {
            format!("{used}; this project's wrapper asks for {name} {v}, not yet downloaded")
        }
        None => format!("{used}; this project's wrapper's {name} is not yet downloaded"),
    }
}

/// [`passed_over`]'s words as a run says them before its output: with
/// where the download is offered (the build tool's tree,
/// [`Tool::download_label`]).
pub fn passed_over_said(tool: Tool, chosen: &Program, root: &Path) -> Option<String> {
    let words = passed_over(tool, chosen, root)?;
    Some(format!(
        "{words} (the build tool's \u{201c}{}\u{201d} downloads it)",
        tool.download_label()
    ))
}

/// Fleet's `maven.home` and `maven.user.settings` of a workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MavenSettings {
    pub home: Option<String>,
    pub user_settings: Option<String>,
}

impl MavenSettings {
    /// Read from settings (`setting` gives a key's value): Fleet's
    /// "Additional maven homes" and "Additional maven user settings
    /// files", each a list, of which the first is taken, or one text.
    pub fn read(setting: &dyn Fn(&str) -> Option<serde_json::Value>) -> MavenSettings {
        let first = |key: &str| {
            match setting(key)? {
                serde_json::Value::String(s) => Some(s),
                serde_json::Value::Array(list) => {
                    list.iter().find_map(|v| v.as_str().map(str::to_string))
                }
                _ => None,
            }
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        };
        MavenSettings {
            home: first("maven.home"),
            user_settings: first("maven.user.settings"),
        }
    }
}

fn maven_settings() -> &'static Mutex<HashMap<PathBuf, MavenSettings>> {
    static SETTINGS: OnceLock<Mutex<HashMap<PathBuf, MavenSettings>>> = OnceLock::new();
    SETTINGS.get_or_init(Default::default)
}

/// Tells the rows run under the workspace `root` Fleet's `maven.home` and
/// `maven.user.settings` (the app, with the workspace's settings, at each
/// settings change).
pub fn set_maven(root: &Path, settings: MavenSettings) {
    let mut all = maven_settings().lock().unwrap_or_else(|e| e.into_inner());
    if settings == MavenSettings::default() {
        all.remove(root);
    } else {
        all.insert(root.to_path_buf(), settings);
    }
}

/// What [`set_maven`] was told for the workspace `dir` is in (the nearest
/// root at or above it).
pub fn maven_settings_of(dir: &Path) -> MavenSettings {
    let all = maven_settings().lock().unwrap_or_else(|e| e.into_inner());
    dir.ancestors()
        .find_map(|d| all.get(d).cloned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrappers_properties_read() {
        let text = "#Gradle\ndistributionBase=GRADLE_USER_HOME\ndistributionUrl=https\\://services.gradle.org/distributions/gradle-8.14.4-bin.zip\n";
        let url = property(text, "distributionUrl").unwrap();
        assert_eq!(
            url,
            "https://services.gradle.org/distributions/gradle-8.14.4-bin.zip"
        );
        assert_eq!(host(&url), Some("services.gradle.org"));
        assert_eq!(
            distribution_name(&url).as_deref(),
            Some("gradle-8.14.4-bin")
        );
        assert_eq!(
            host("https://user@nexus.corp.example:8443/x"),
            Some("nexus.corp.example")
        );
        assert!(property("# distributionUrl=x", "distributionUrl").is_none());
    }

    #[test]
    fn a_downloaded_distribution_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let dists = dir.path().join("gradle-8.14.4-bin");
        assert!(installed_below(&dists, "gradle").is_none());
        let bin = dists.join("abc123").join("gradle-8.14.4").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("gradle"), "").unwrap();
        assert_eq!(installed_below(&dists, "gradle"), Some(bin.join("gradle")));
        let m = dir.path().join("apache-maven-3.9.9").join("h1").join("bin");
        std::fs::create_dir_all(&m).unwrap();
        std::fs::write(m.join("mvn"), "").unwrap();
        assert_eq!(
            installed_below(&dir.path().join("apache-maven-3.9.9"), "mvn"),
            Some(m.join("mvn"))
        );
    }

    fn wrapped(root: &Path, gradle: bool) {
        let (script, props, url) = if gradle {
            (
                "gradlew",
                "gradle/wrapper/gradle-wrapper.properties",
                "https\\://services.gradle.org/distributions/gradle-8.14.4-bin.zip",
            )
        } else {
            (
                "mvnw",
                ".mvn/wrapper/maven-wrapper.properties",
                "https://repo.maven.apache.org/maven2/org/apache/maven/apache-maven/3.9.9/apache-maven-3.9.9-bin.zip",
            )
        };
        let script = if cfg!(windows) && gradle {
            "gradlew.bat"
        } else if cfg!(windows) {
            "mvnw.cmd"
        } else {
            script
        };
        std::fs::write(root.join(script), "").unwrap();
        let props = root.join(props);
        std::fs::create_dir_all(props.parent().unwrap()).unwrap();
        std::fs::write(props, format!("distributionUrl={url}\n")).unwrap();
    }

    /// The one rule, each branch: the wrapper once its distribution is
    /// there; else `PATH`'s (Maven: `maven.home` first); else the wrapper,
    /// naming where it downloads from.
    #[test]
    fn the_wrapper_only_once_its_distribution_is_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        let (root, home) = (dir.path().join("p"), dir.path().join("home"));
        std::fs::create_dir_all(&root).unwrap();
        // No wrapper: `PATH`'s, found or not.
        assert_eq!(gradle_with(&root, Some(&home), false).how, How::Path);
        assert_eq!(maven_with(&root, None, Some(&home), true).program, "mvn");
        wrapped(&root, true);
        wrapped(&root, false);
        // A wrapper not downloaded: `PATH`'s where there is one.
        let g = gradle_with(&root, Some(&home), true);
        assert_eq!((g.program.as_str(), &g.how), ("gradle", &How::Path));
        let m = maven_with(&root, None, Some(&home), true);
        assert_eq!((m.program.as_str(), &m.how), ("mvn", &How::Path));
        // Nothing on `PATH`: the wrapper, which downloads.
        let g = gradle_with(&root, Some(&home), false);
        assert!(g.is_wrapper());
        assert!(
            matches!(&g.how, How::WrapperDownloads(u) if host(u) == Some("services.gradle.org"))
        );
        let m = maven_with(&root, None, Some(&home), false);
        assert!(
            matches!(&m.how, How::WrapperDownloads(u) if host(u) == Some("repo.maven.apache.org"))
        );
        // Fleet's `maven.home` before `PATH` and before a download.
        let mh = dir.path().join("maven-home");
        std::fs::create_dir_all(mh.join("bin")).unwrap();
        let mvn = mh
            .join("bin")
            .join(if cfg!(windows) { "mvn.cmd" } else { "mvn" });
        std::fs::write(&mvn, "").unwrap();
        let m = maven_with(&root, mh.to_str(), Some(&home), false);
        assert_eq!((m.program, m.how), (mvn.display().to_string(), How::Home));
        // Downloaded: the wrapper, whatever else is there.
        let bin = if cfg!(windows) {
            "gradle.bat"
        } else {
            "gradle"
        };
        let dist = home.join("wrapper/dists/gradle-8.14.4-bin/abc/gradle-8.14.4/bin");
        std::fs::create_dir_all(&dist).unwrap();
        std::fs::write(dist.join(bin), "").unwrap();
        let g = gradle_with(&root, Some(&home), true);
        assert_eq!(g.how, How::Wrapper);
        let dist = home.join("wrapper/dists/apache-maven-3.9.9/h1/bin");
        std::fs::create_dir_all(&dist).unwrap();
        std::fs::write(dist.join("mvn"), "").unwrap();
        let m = maven_with(&root, mh.to_str(), Some(&home), true);
        assert_eq!(m.how, How::Wrapper);
    }

    #[test]
    fn a_wrappers_version_is_read_from_its_url() {
        let g = "https://services.gradle.org/distributions/gradle-8.7-bin.zip";
        assert_eq!(gradle_wrapper_version(g).as_deref(), Some("8.7"));
        let g = "https://services.gradle.org/distributions/gradle-8.14.4-all.zip";
        assert_eq!(gradle_wrapper_version(g).as_deref(), Some("8.14.4"));
        let m = "https://repo.maven.apache.org/maven2/org/apache/maven/apache-maven/3.9.9/apache-maven-3.9.9-bin.zip";
        assert_eq!(maven_wrapper_version(m).as_deref(), Some("3.9.9"));
        assert_eq!(gradle_wrapper_version("https://example.com/odd.zip"), None);
        assert_eq!(maven_wrapper_version(g), None);
    }

    /// The words, each branch: `PATH`'s Gradle, `PATH`'s and
    /// `maven.home`'s Maven, a version known or not.
    #[test]
    fn the_passed_over_wrapper_is_said_in_words() {
        let path = |p: &str| Program {
            program: p.into(),
            how: How::Path,
        };
        assert_eq!(
            passed_over_words(Tool::Gradle, &path("gradle"), Some("8.7")),
            "gradle from PATH; this project's wrapper asks for Gradle 8.7, not yet downloaded"
        );
        assert_eq!(
            passed_over_words(Tool::Gradle, &path("gradle"), None),
            "gradle from PATH; this project's wrapper's Gradle is not yet downloaded"
        );
        assert_eq!(
            passed_over_words(Tool::Maven, &path("mvn"), Some("3.9.9")),
            "mvn from PATH; this project's wrapper asks for Maven 3.9.9, not yet downloaded"
        );
        let home = Program {
            program: "/opt/maven/bin/mvn".into(),
            how: How::Home,
        };
        assert_eq!(
            passed_over_words(Tool::Maven, &home, Some("3.9.9")),
            "mvn from maven.home (/opt/maven/bin/mvn); this project's wrapper asks for Maven 3.9.9, not yet downloaded"
        );
    }

    /// When it is said and when the download is offered: only with a
    /// wrapper not downloaded; said only where the machine's program
    /// starts in its place, offered also where the wrapper itself will
    /// download on the click.
    #[test]
    fn the_passed_over_wrapper_is_said_only_while_not_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        let (root, home) = (dir.path().join("p"), dir.path().join("home"));
        std::fs::create_dir_all(&root).unwrap();
        // No wrapper: nothing said, nothing offered.
        let g = gradle_with(&root, Some(&home), true);
        assert_eq!(passed_over(Tool::Gradle, &g, &root), None);
        assert!(!wrapper_not_downloaded(Tool::Gradle, &g, &root));
        let m = maven_with(&root, None, Some(&home), true);
        assert_eq!(passed_over(Tool::Maven, &m, &root), None);
        assert!(!wrapper_not_downloaded(Tool::Maven, &m, &root));
        wrapped(&root, true);
        wrapped(&root, false);
        // Not downloaded, `PATH`'s in its place: said, and offered.
        let g = gradle_with(&root, Some(&home), true);
        assert_eq!(
            passed_over(Tool::Gradle, &g, &root).as_deref(),
            Some("gradle from PATH; this project's wrapper asks for Gradle 8.14.4, not yet downloaded")
        );
        assert!(wrapper_not_downloaded(Tool::Gradle, &g, &root));
        assert_eq!(
            passed_over_said(Tool::Gradle, &g, &root).as_deref(),
            Some("gradle from PATH; this project's wrapper asks for Gradle 8.14.4, not yet downloaded (the build tool's \u{201c}Download the wrapper's Gradle\u{201d} downloads it)")
        );
        let m = maven_with(&root, None, Some(&home), true);
        assert_eq!(
            passed_over(Tool::Maven, &m, &root).as_deref(),
            Some("mvn from PATH; this project's wrapper asks for Maven 3.9.9, not yet downloaded")
        );
        assert!(wrapper_not_downloaded(Tool::Maven, &m, &root));
        // Nothing on `PATH`: the wrapper starts (and downloads); nothing
        // passed over to say, the download still offered.
        let g = gradle_with(&root, Some(&home), false);
        assert_eq!(passed_over(Tool::Gradle, &g, &root), None);
        assert!(wrapper_not_downloaded(Tool::Gradle, &g, &root));
        // Downloaded: the wrapper; nothing said, nothing offered.
        let bin = if cfg!(windows) {
            "gradle.bat"
        } else {
            "gradle"
        };
        let dist = home.join("wrapper/dists/gradle-8.14.4-bin/abc/gradle-8.14.4/bin");
        std::fs::create_dir_all(&dist).unwrap();
        std::fs::write(dist.join(bin), "").unwrap();
        let g = gradle_with(&root, Some(&home), true);
        assert_eq!(passed_over(Tool::Gradle, &g, &root), None);
        assert!(!wrapper_not_downloaded(Tool::Gradle, &g, &root));
        let dist = home.join("wrapper/dists/apache-maven-3.9.9/h1/bin");
        std::fs::create_dir_all(&dist).unwrap();
        std::fs::write(dist.join("mvn"), "").unwrap();
        let m = maven_with(&root, None, Some(&home), true);
        assert_eq!(passed_over(Tool::Maven, &m, &root), None);
        assert!(!wrapper_not_downloaded(Tool::Maven, &m, &root));
    }

    #[test]
    fn a_workspaces_maven_settings_reach_the_folders_below_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert_eq!(
            maven_settings_of(&root.join("svc")),
            MavenSettings::default()
        );
        let told = MavenSettings {
            home: Some("/opt/maven".into()),
            user_settings: Some("/etc/maven/corp.xml".into()),
        };
        set_maven(root, told.clone());
        assert_eq!(maven_settings_of(&root.join("svc/core")), told);
        set_maven(root, MavenSettings::default());
        assert_eq!(maven_settings_of(root), MavenSettings::default());
    }
}
