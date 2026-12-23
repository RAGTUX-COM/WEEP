//! The JDK as WEEP's sixth toolchain kind (the Java and Kotlin pack's rung
//! 2, decision 7, `docs/java.md` "Rung 2: the JDK"). A toolchain is a
//! **Java home**: a folder with `bin/java` and the `release` file every JDK
//! since 9 (and most builds of 8) carries, whose `JAVA_VERSION` and
//! `IMPLEMENTOR` lines name it with no process started.
//!
//! - **Found** from files alone ([`discover`]): `JAVA_HOME`, the `java` on
//!   `PATH` (links followed: a distribution's `/usr/bin/java` through
//!   `/etc/alternatives`, nixpkgs' into `lib/openjdk`; a version manager's
//!   shim, which is no home's, is passed over; macOS' own `/usr/bin/java`
//!   is Apple's launcher, whose JDK is read from the folders it looks in,
//!   [`Env::apple_java`], and which is never run), IntelliJ's downloads
//!   (`~/.jdks`), SDKMAN's, asdf's, mise's and jenv's installs, Gradle's
//!   provisioned toolchains (`~/.gradle/jdks`), the platform's usual folders
//!   ([`usual_folders`]: `/usr/lib/jvm` and its kin; macOS'
//!   `JavaVirtualMachines/*/Contents/Home` and Homebrew's `openjdk`; the
//!   vendors' folders under Windows' `Program Files`), and Fleet's
//!   **`java.runtimes`** ("List of JDKs/JREs homes on the local machine",
//!   [`Kind::list_key`]), each entry read by [`from_folder`], which takes a
//!   home, a macOS bundle or a `java`.
//! - **The pin** ([`pin::pinned`]): a version manager's file
//!   (`.sdkmanrc`'s `java=`, `.tool-versions`' `java` line, jenv's
//!   `.java-version`), else Gradle's toolchain (`JavaLanguageVersion.of(N)`,
//!   Kotlin's `jvmToolchain(N)`) or Maven's `maven.compiler.release`, read
//!   as text. [`detect`] picks the JDK it names; a pin nothing installed
//!   meets is [`Discovery::missing`], said with [`install`]'s line, and
//!   **WEEP downloads no JDK**. What is detected is shown (the status
//!   item, the selector) but not applied: the kind does not follow the pin
//!   ([`Kind::follows_pin`] false, as the .NET SDK's; the owner's decision
//!   of 2026-12-22, `docs/java.md` point 10), so with nothing chosen WEEP
//!   changes nothing and every process of the workspace runs the `java`
//!   its environment gives, as before the kind.
//! - **Probed** ([`probe`]) only where a home has no `release` file:
//!   `bin/java -version`, with a timeout. Every other version is the file's.
//! - **Chosen** (the selector, `choose-jdk`, the `toolchains` setting):
//!   `JAVA_HOME` set to it and its `bin` first on `PATH` for every process
//!   under the workspace ([`crate::resolve`]); Fleet's
//!   `java.terminal.addJavaToolchain` gives a new terminal the same
//!   ([`Kind::terminal_key`]). A Java language server is told of it in its
//!   settings ([`server`]: `java.configuration.runtimes`,
//!   `java.import.gradle.java.home`). Chosen or not, the server runs on a
//!   JDK it can run on ([`server::environment`]).

use crate::{Discovery, Kind, Toolchain};
use std::cmp::Ordering;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;

pub mod pin;
pub mod server;

pub use pin::{pinned, Pin, Want};

/// The kind's id: the `kind` of a `toolchains` entry, the language rows'
/// `toolchain`.
pub const ID: &str = "jdk";

pub const KIND: Kind = Kind {
    id: ID,
    name: "Java",
    // A Java or Kotlin file (rule 4: a build file alone brings nothing,
    // `docs/java.md` "What makes the tools show"; a `.kts` script neither).
    extensions: &["java", "kt"],
    discover,
    from_folder,
    probe,
    // `java` names no JDK on its command line.
    opt_out: |_, _| false,
    programs: &["java"],
    install,
    // "Select Java JDK...", "Add Java JDK..." (WEEP's words in Node's
    // form; Fleet's own item read "Select JDK" with no JDK chosen, seen).
    noun: "JDK",
    list_key: Some("java.runtimes"),
    // The owner's decision of 2026-12-22 (`docs/java.md` point 10): as the
    // .NET SDK's, the detected JDK is shown, never applied unchosen; the
    // workspace's processes keep the environment's `java` until the user
    // chooses one.
    follows_pin: false,
    program_keys: &[],
    // Fleet's: "Add workspace java runtime binaries to 'PATH' environment
    // variable and set properly 'JAVA_HOME' environment variable".
    terminal_key: Some("java.terminal.addJavaToolchain"),
    run_paths_key: None,
};

/// How long `java -version` may take (an estimate, as Go's).
const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// The program's file name.
fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

// ---- versions ---------------------------------------------------------------------

/// A Java version as a `release` file, `java -version` and the version
/// managers write it: `21.0.13.1`, `17`, `1.8.0_392`, `21.0.2+13`,
/// `25-ea`. The old `1.N` form is read as `N` (`1.8.0_392` is 8.0.392).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JavaVersion(pub Vec<u64>);

impl JavaVersion {
    pub fn parse(text: &str) -> Option<JavaVersion> {
        let text = text.trim().trim_matches('"');
        // The version proper ends at a build (`+13`), a pre-release (`-ea`)
        // or a vendor's word.
        let text = text.split(['+', '-', ' ']).next()?;
        let mut parts: Vec<u64> = Vec::new();
        for part in text.split(['.', '_']) {
            let digits = part
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(part.len());
            if digits == 0 {
                break;
            }
            parts.push(part[..digits].parse().ok()?);
            if digits < part.len() {
                break;
            }
        }
        if parts.first() == Some(&1) && parts.len() > 1 {
            parts.remove(0);
        }
        (!parts.is_empty()).then_some(JavaVersion(parts))
    }

    /// The feature release (`21`, `8`).
    pub fn major(&self) -> u64 {
        self.0[0]
    }

    /// Whether this version is `want` or a later update of it (`21.0.2.1`
    /// for `21.0.2`, any 21 for `21`).
    pub fn starts_with(&self, want: &JavaVersion) -> bool {
        self.0.len() >= want.0.len() && self.0[..want.0.len()] == want.0[..]
    }
}

impl PartialOrd for JavaVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for JavaVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp(&other.0)
    }
}

impl std::fmt::Display for JavaVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts: Vec<String> = self.0.iter().map(u64::to_string).collect();
        f.write_str(&parts.join("."))
    }
}

/// A toolchain's version, from its files or its probe.
pub fn version_of(t: &Toolchain) -> Option<JavaVersion> {
    t.version.as_deref().and_then(JavaVersion::parse)
}

// ---- a home and its `release` file -------------------------------------------------

/// A `KEY="value"` line's value in a `release` file's text.
pub fn release_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (k, v) = line.split_once('=')?;
        (k.trim() == key).then(|| v.trim().trim_matches('"').to_string())
    })
}

/// Whether `dir` is a Java home: its `bin/java` and its `release` file, or
/// (a home without one) its runtime image (`lib/modules`, 9 and later) or
/// `rt.jar` (8 and before). `/usr` with its `/usr/bin/java` is none.
pub fn is_home(dir: &Path) -> bool {
    dir.join("bin").join(exe("java")).is_file()
        && (dir.join("release").is_file()
            || dir.join("lib").join("modules").is_file()
            || dir.join("lib").join("rt.jar").is_file()
            || dir.join("jre").join("lib").join("rt.jar").is_file())
}

/// The home a folder means: itself, a macOS bundle's `Contents/Home`,
/// Homebrew's `libexec/openjdk.jdk/Contents/Home`, or the home its
/// `bin/java` lies in (nixpkgs' package, whose `bin` is a link into
/// `lib/openjdk/bin`).
fn home_in(dir: &Path) -> Option<PathBuf> {
    let bundle = |d: &Path| d.join("Contents").join("Home");
    [
        dir.to_path_buf(),
        bundle(dir),
        bundle(&dir.join("libexec").join("openjdk.jdk")),
    ]
    .into_iter()
    .find(|d| is_home(d))
    .or_else(|| home_of_program(&dir.join("bin").join(exe("java"))))
}

/// `path` with its links followed, as the tools write it: on Windows
/// without the `\\?\` that `canonicalize` puts before it (a JVM refuses
/// `\\?\C:\…` as `user.home`, `gradle.bat` and `JAVA_HOME` take it as no
/// home, and the selector would show it), `\\?\UNC\` as `\\`. A home
/// becomes `JAVA_HOME` and the server's settings, so its form matters.
pub(crate) fn real_path(path: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(path).ok()?;
    if cfg!(windows) {
        if let Some(text) = real.to_str() {
            if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
                return Some(PathBuf::from(format!(r"\\{rest}")));
            }
            if let Some(rest) = text.strip_prefix(r"\\?\") {
                let drive = rest.as_bytes();
                if drive.len() >= 2 && drive[0].is_ascii_alphabetic() && drive[1] == b':' {
                    return Some(PathBuf::from(rest));
                }
            }
        }
    }
    Some(real)
}

/// The home of a `java` program: the folder above its `bin`, links
/// followed, where that folder is a home.
pub fn home_of_program(java: &Path) -> Option<PathBuf> {
    let real = real_path(java)?;
    let bin = real.parent()?;
    if bin.file_name()? != "bin" {
        return None;
    }
    let home = bin.parent()?;
    is_home(home).then(|| home.to_path_buf())
}

/// The JDK at `home`, when it is one: its version and vendor from its
/// `release` file, its programs from its `bin`.
fn installation(home: &Path) -> Option<Toolchain> {
    if !is_home(home) {
        return None;
    }
    // nixpkgs' home is a folder of links into `lib/openjdk`, where the
    // `release` file is: the home `bin/java` really lies in.
    let home = real_path(&home.join("bin").join(exe("java")))
        .and_then(|java| Some(java.parent()?.parent()?.to_path_buf()))
        .filter(|h| is_home(h))
        .or_else(|| real_path(home))
        .unwrap_or_else(|| home.to_path_buf());
    let release = std::fs::read_to_string(home.join("release")).unwrap_or_default();
    let version = release_value(&release, "JAVA_VERSION").filter(|v| !v.is_empty());
    let vendor = release_value(&release, "IMPLEMENTOR")
        .filter(|v| !v.is_empty() && v != "N/A")
        .map(|v| vendor_name(&v));
    let bin = home.join("bin");
    let jre = !bin.join(exe("javac")).is_file();
    let tag = match (vendor, jre) {
        (Some(v), true) => Some(format!("{v}, JRE")),
        (Some(v), false) => Some(v),
        (None, true) => Some("JRE".into()),
        (None, false) => None,
    };
    let word = version.as_deref().unwrap_or("Java");
    Some(Toolchain {
        kind: ID,
        key: home.display().to_string(),
        name: format!("{word} ({})", crate::tilde(&home)),
        short: KIND.name.into(),
        version,
        source: String::new(),
        tools: crate::tools_in(&bin),
        path: vec![bin],
        env: vec![("JAVA_HOME".into(), home.display().to_string())],
        tag,
        project: None,
        home: Some(home),
    })
}

/// A vendor's name as the selector's row shows it: the `IMPLEMENTOR` line
/// without its company's form (`Azul Systems, Inc.` is `Azul Systems`).
fn vendor_name(implementor: &str) -> String {
    let mut name = implementor.trim();
    for tail in [", Inc.", " Inc.", " Corporation", " s.r.o.", " SE", " Ltd."] {
        name = name.strip_suffix(tail).unwrap_or(name);
    }
    name.trim_end_matches([',', '.']).trim().to_string()
}

/// A JDK named by its home, a macOS bundle, a folder holding one home
/// (Gradle's older provisioned layout) or its `java` (a `java.runtimes`
/// entry, a `toolchains` entry's path, the selector's added folder).
pub fn from_folder(path: &Path) -> Option<Toolchain> {
    if path.is_file() {
        return installation(&home_of_program(path)?);
    }
    if let Some(home) = home_in(path) {
        return installation(&home);
    }
    // `bin` named for its home.
    if path.file_name().is_some_and(|n| n == "bin") {
        if let Some(home) = path.parent().and_then(home_in) {
            return installation(&home);
        }
    }
    let mut children = subfolders(path);
    if children.len() == 1 {
        return installation(&home_in(&children.remove(0))?);
    }
    None
}

/// The folders in `dir`, by name (hidden ones left out).
fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    out.sort();
    out
}

// ---- discovery --------------------------------------------------------------------

/// A folder whose subfolders are homes, and where it is said to come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parent {
    /// The selector's and the detection's word for it (`SDKMAN`, `asdf`,
    /// `~/.jdks`, `/usr/lib/jvm`).
    pub source: String,
    pub dir: PathBuf,
    /// Only subfolders whose names start so (Homebrew's `opt` holds every
    /// formula: `openjdk` alone).
    pub prefix: Option<&'static str>,
    /// A version manager whose pin names its subfolders.
    pub manager: Option<pin::Manager>,
}

impl Parent {
    fn new(source: impl Into<String>, dir: PathBuf) -> Parent {
        Parent {
            source: source.into(),
            dir,
            prefix: None,
            manager: None,
        }
    }

    fn manager(mut self, manager: pin::Manager) -> Parent {
        self.manager = Some(manager);
        self
    }

    /// Its subfolders that may be homes.
    fn folders(&self) -> Vec<PathBuf> {
        subfolders(&self.dir)
            .into_iter()
            .filter(|p| {
                self.prefix.is_none_or(|prefix| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with(prefix))
                })
            })
            .collect()
    }
}

/// What discovery reads of the process's environment, given for tests.
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub path: Option<OsString>,
    /// `JAVA_HOME`, when set.
    pub java_home: Option<PathBuf>,
    /// The folders whose subfolders are homes, in the order they are read:
    /// the version managers', the IDEs' and Gradle's, then the platform's.
    pub parents: Vec<Parent>,
    /// macOS' `/usr/bin/java`, there with or without a JDK: Apple's
    /// launcher (the program `/usr/libexec/java_home` is too), which runs
    /// the newest JDK of the `JavaVirtualMachines` folders, and with none
    /// there says how to get one. `None` on the other platforms.
    pub apple_java: Option<PathBuf>,
}

impl Env {
    pub fn from_process() -> Env {
        let var = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let home = crate::home();
        let mut parents = own_folders(&var, home.as_deref());
        parents.extend(usual_folders(Os::current(), &var, home.as_deref()));
        Env {
            path: std::env::var_os("PATH"),
            java_home: var("JAVA_HOME"),
            parents,
            apple_java: cfg!(target_os = "macos").then(|| PathBuf::from(APPLE_JAVA)),
        }
    }

    /// The home of the `java` on `PATH`: the one its links lead into, or
    /// the one Apple's launcher runs ([`Env::apple_java`]; seen on macOS
    /// 27.2: `java_home` answers the highest version of the system's and
    /// the user's folder together). Files alone: the launcher with no JDK
    /// to run would send the user to a download.
    fn path_home(&self) -> Option<PathBuf> {
        let java = crate::find_on("java", self.path.as_deref())?;
        if self.apple_java.as_ref() != Some(&java) {
            return home_of_program(&java);
        }
        self.parents
            .iter()
            .filter(|p| p.dir.ends_with(JAVA_VIRTUAL_MACHINES))
            .flat_map(Parent::folders)
            .filter_map(|dir| from_folder(&dir))
            .max_by_key(version_of)
            .and_then(|t| t.home)
    }
}

/// Apple's launcher ([`Env::apple_java`]).
const APPLE_JAVA: &str = "/usr/bin/java";
/// The folder macOS' JDKs are installed in, under `/` and the user's home.
const JAVA_VIRTUAL_MACHINES: &str = "Library/Java/JavaVirtualMachines";

/// The folders the user's own tools put JDKs in: SDKMAN's
/// (`$SDKMAN_DIR`, else `~/.sdkman`), asdf's (`$ASDF_DATA_DIR`, else
/// `~/.asdf`), mise's (`$MISE_DATA_DIR`, else `$XDG_DATA_HOME/mise`, else
/// `~/.local/share/mise`), jenv's (`$JENV_ROOT`, else `~/.jenv`; its
/// versions are links to homes), IntelliJ's downloads (`~/.jdks`) and
/// Gradle's provisioned toolchains (`$GRADLE_USER_HOME`, else
/// `~/.gradle`, its `jdks`).
pub fn own_folders(var: &dyn Fn(&str) -> Option<PathBuf>, home: Option<&Path>) -> Vec<Parent> {
    use pin::Manager;
    let under = |name: &str, rest: &str| var(name).or_else(|| home.map(|h| h.join(rest)));
    let mut out = Vec::new();
    if let Some(dir) = under("SDKMAN_DIR", ".sdkman") {
        out.push(
            Parent::new("SDKMAN", dir.join("candidates").join("java")).manager(Manager::Sdkman),
        );
    }
    if let Some(dir) = under("ASDF_DATA_DIR", ".asdf") {
        out.push(Parent::new("asdf", dir.join("installs").join("java")).manager(Manager::Asdf));
    }
    let mise = var("MISE_DATA_DIR")
        .or_else(|| var("XDG_DATA_HOME").map(|d| d.join("mise")))
        .or_else(|| home.map(|h| h.join(".local").join("share").join("mise")));
    if let Some(dir) = mise {
        out.push(Parent::new("mise", dir.join("installs").join("java")).manager(Manager::Asdf));
    }
    if let Some(dir) = under("JENV_ROOT", ".jenv") {
        out.push(Parent::new("jenv", dir.join("versions")).manager(Manager::Jenv));
    }
    if let Some(home) = home {
        out.push(Parent::new("~/.jdks", home.join(".jdks")));
    }
    if let Some(dir) = under("GRADLE_USER_HOME", ".gradle") {
        out.push(Parent::new("Gradle", dir.join("jdks")));
    }
    out
}

/// The platform whose usual folders are read: the one WEEP runs on, or
/// another for the tests of its layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Linux,
    Mac,
    Windows,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }
}

/// Where the platform's installers put JDKs: the distributions'
/// `/usr/lib/jvm` (and Fedora's `/usr/lib64/jvm`), Oracle's `/usr/java`
/// and `/opt` folders; macOS' `JavaVirtualMachines` (the system's and the
/// user's, IntelliJ's downloads there) with each JDK a bundle, and
/// Homebrew's `openjdk` formulae; the vendors' folders under Windows'
/// `Program Files` (Oracle's `Java`, Adoptium's, Azul's, Microsoft's,
/// Amazon's, BellSoft's, IBM's).
pub fn usual_folders(
    os: Os,
    var: &dyn Fn(&str) -> Option<PathBuf>,
    home: Option<&Path>,
) -> Vec<Parent> {
    let fixed = |dirs: &[&str]| -> Vec<Parent> {
        dirs.iter()
            .map(|d| Parent::new(*d, PathBuf::from(d)))
            .collect()
    };
    match os {
        Os::Linux => fixed(&[
            "/usr/lib/jvm",
            "/usr/lib64/jvm",
            "/usr/java",
            "/opt/java",
            "/opt/jdk",
        ]),
        Os::Mac => {
            let system = Path::new("/").join(JAVA_VIRTUAL_MACHINES);
            let mut out = vec![Parent::new(system.display().to_string(), system)];
            if let Some(home) = home {
                out.push(Parent::new(
                    "~/Library/Java/JavaVirtualMachines",
                    home.join(JAVA_VIRTUAL_MACHINES),
                ));
            }
            for brew in ["/opt/homebrew/opt", "/usr/local/opt"] {
                out.push(Parent {
                    prefix: Some("openjdk"),
                    ..Parent::new("Homebrew", PathBuf::from(brew))
                });
            }
            out
        }
        Os::Windows => {
            let vendors = [
                "Java",
                "Eclipse Adoptium",
                "Zulu",
                "Microsoft",
                "Amazon Corretto",
                "BellSoft",
                "Semeru",
                "OpenJDK",
            ];
            let mut out = Vec::new();
            for program_files in ["ProgramFiles", "ProgramW6432"] {
                let Some(dir) = var(program_files) else {
                    continue;
                };
                for vendor in vendors {
                    let parent = dir.join(vendor);
                    if !out.iter().any(|p: &Parent| p.dir == parent) {
                        out.push(Parent::new(parent.display().to_string(), parent));
                    }
                }
            }
            out
        }
    }
}

pub fn discover(root: &Path) -> Discovery {
    discover_in(root, &Env::from_process())
}

/// [`discover`] against a given environment.
pub fn discover_in(root: &Path, env: &Env) -> Discovery {
    let mut out = Discovery::default();
    let mut add = |t: Option<Toolchain>, source: &str| {
        let Some(mut t) = t else {
            return;
        };
        if out.find(&t.key).is_none() {
            t.source = source.to_string();
            out.toolchains.push(t);
        }
    };
    if let Some(dir) = &env.java_home {
        add(from_folder(dir), "JAVA_HOME");
    }
    if let Some(home) = env.path_home() {
        add(installation(&home), "PATH");
    }
    for parent in &env.parents {
        // Newest first within a folder.
        let mut found: Vec<Toolchain> = parent
            .folders()
            .iter()
            .filter_map(|dir| from_folder(dir))
            .collect();
        found.sort_by_key(|t| std::cmp::Reverse(version_of(t)));
        for t in found {
            add(Some(t), &parent.source);
        }
        // A parent that is itself a home (`/opt/jdk`).
        if parent.manager.is_none() {
            add(
                home_in(&parent.dir).and_then(|h| installation(&h)),
                &parent.source,
            );
        }
    }
    detect(&mut out, root, env);
    out
}

/// The key of the toolchain that a version manager's `name` is (the
/// install folder of that name in one of its folders).
fn named_by_manager(
    found: &Discovery,
    env: &Env,
    manager: pin::Manager,
    name: &str,
) -> Option<String> {
    env.parents
        .iter()
        .filter(|p| p.manager == Some(manager))
        .map(|p| p.dir.join(name))
        .filter(|dir| dir.exists())
        .find_map(|dir| from_folder(&dir))
        .and_then(|t| found.find(&t.key).map(|t| t.key.clone()))
}

/// Sets `detected`, `reason` and `missing`: the JDK the workspace's pin
/// names; without one `JAVA_HOME`'s, else `PATH`'s, else SDKMAN's
/// default, else the newest found.
pub fn detect(out: &mut Discovery, root: &Path, env: &Env) {
    out.detected = None;
    out.reason = None;
    out.missing = None;
    let by_source = |s: &str| out.toolchains.iter().find(|t| t.source == s);
    let sdkman_default = env
        .parents
        .iter()
        .find(|p| p.manager == Some(pin::Manager::Sdkman))
        .and_then(|p| from_folder(&p.dir.join("current")))
        .and_then(|t| out.find(&t.key));
    let newest = out
        .toolchains
        .iter()
        .max_by(|a, b| version_of(a).cmp(&version_of(b)));
    let default = by_source("JAVA_HOME")
        .map(|t| (t, "JAVA_HOME"))
        .or_else(|| by_source("PATH").map(|t| (t, "PATH")))
        .or_else(|| sdkman_default.map(|t| (t, "SDKMAN default")))
        .or_else(|| newest.map(|t| (t, "newest found")))
        .map(|(t, why)| (t.key.clone(), why.to_string()));
    let Some(pin) = pinned(root) else {
        if let Some((key, why)) = default {
            out.detected = Some(key);
            out.reason = Some(why);
        }
        return;
    };
    let chosen = match &pin.want {
        Want::Named {
            manager,
            name,
            version,
        } => named_by_manager(out, env, *manager, name).or_else(|| {
            let version = version.as_ref()?;
            pick(out, |v| v.starts_with(version))
        }),
        Want::Feature(major) => pick(out, |v| v.major() == *major),
        Want::AtLeast(major) => {
            // The lowest release that meets it, its newest update; but the
            // default where it meets it.
            let lowest = out
                .toolchains
                .iter()
                .filter_map(version_of)
                .map(|v| v.major())
                .filter(|m| m >= major)
                .min();
            default
                .as_ref()
                .and_then(|(key, _)| out.find(key))
                .filter(|t| version_of(t).is_some_and(|v| v.major() >= *major))
                .map(|t| t.key.clone())
                .or_else(|| pick(out, |v| Some(v.major()) == lowest))
        }
    };
    match chosen {
        Some(key) => {
            out.detected = Some(key);
            out.reason = Some(pin.file.clone());
        }
        None => {
            if let Some((key, why)) = default {
                out.detected = Some(key);
                out.reason = Some(why);
            }
            // A home without a `release` file waits for the probe before
            // anything is called missing.
            if out.toolchains.iter().all(|t| version_of(t).is_some()) {
                out.missing = Some(pin.want.to_string());
                out.reason = Some(pin.file.clone());
            }
        }
    }
}

/// The JDK whose version meets `wanted`: `JAVA_HOME`'s, else `PATH`'s,
/// else the newest that does.
fn pick(found: &Discovery, wanted: impl Fn(&JavaVersion) -> bool) -> Option<String> {
    let meets = |t: &&Toolchain| version_of(t).is_some_and(|v| wanted(&v));
    let at = |s: &str| {
        found
            .toolchains
            .iter()
            .filter(|t| t.source == s)
            .find(meets)
    };
    at("JAVA_HOME")
        .or_else(|| at("PATH"))
        .or_else(|| {
            found
                .toolchains
                .iter()
                .filter(meets)
                .max_by(|a, b| version_of(a).cmp(&version_of(b)))
        })
        .map(|t| t.key.clone())
}

/// The line that installs a JDK the workspace asks for, as
/// [`Discovery::missing`] holds it ([`Want`]'s words): SDKMAN's own line
/// for a name of its form (`21.0.2-tem`), asdf's and mise's for theirs
/// (`temurin-21.0.2+13.0.LTS`), else the platform's package of that
/// release. WEEP never runs it.
pub fn install(missing: &str) -> String {
    install_on(Os::current(), missing)
}

/// [`install`] for a given platform.
pub fn install_on(os: Os, missing: &str) -> String {
    let missing = missing.trim();
    let plain = missing.ends_with(pin::OR_LATER) || missing.chars().all(|c| c.is_ascii_digit());
    if !plain {
        if missing.starts_with(|c: char| c.is_ascii_digit()) && missing.contains('-') {
            return format!("sdk install java {missing}");
        }
        if missing.starts_with(|c: char| c.is_ascii_alphabetic()) {
            return format!("asdf install java {missing} (or mise install java@{missing})");
        }
    }
    let major = JavaVersion::parse(missing).map_or(21, |v| v.major());
    match os {
        Os::Mac => format!("brew install openjdk@{major}"),
        Os::Windows => format!("winget install EclipseAdoptium.Temurin.{major}.JDK"),
        Os::Linux => {
            format!("sudo apt install openjdk-{major}-jdk (or your system's JDK {major} package)")
        }
    }
}

// ---- the probe --------------------------------------------------------------------

/// The version in `java -version`'s words (`openjdk version "21.0.13"
/// 2026-11-17`, `java version "1.8.0_392"`).
pub fn version_in_words(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (_, rest) = line.split_once(" version \"")?;
        let (version, _) = rest.split_once('"')?;
        JavaVersion::parse(version).map(|_| version.to_string())
    })
}

/// Runs `java -version` with stdin closed and no options of the
/// environment's (`JAVA_TOOL_OPTIONS`, `_JAVA_OPTIONS`,
/// `JDK_JAVA_OPTIONS`): its version; `None` past the timeout (the process
/// killed), on a failure or when it does not start. Nothing is written:
/// no `user.home` folder is touched by `-version`.
pub fn version_of_program(java: &Path) -> Option<String> {
    use std::io::Read;
    let mut command = std::process::Command::new(java);
    command
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .env_remove("JAVA_TOOL_OPTIONS")
        .env_remove("_JAVA_OPTIONS")
        .env_remove("JDK_JAVA_OPTIONS");
    if let Some(dir) = java.parent() {
        command.current_dir(dir);
    }
    crate::no_window(&mut command);
    let mut child = command.spawn().ok()?;
    let mut err = child.stderr.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = (&mut err).take(16 * 1024).read_to_string(&mut text);
        text
    });
    let deadline = std::time::Instant::now() + PROBE_TIMEOUT;
    let status = loop {
        if let Some(status) = child.try_wait().ok()? {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let text = reader.join().ok()?;
    if !status.success() {
        return None;
    }
    version_in_words(&text)
}

/// Asks the `java` of each home whose version its files do not say, then
/// detects again with the versions known. A home with a `release` file
/// runs nothing.
pub fn probe(root: &Path, found: &mut Discovery) {
    for t in &mut found.toolchains {
        if t.version.is_some() {
            continue;
        }
        let Some(java) = t.tool("java").map(Path::to_path_buf) else {
            continue;
        };
        if let Some(version) = version_of_program(&java) {
            t.name = t.name.replacen("Java", &version, 1);
            t.version = Some(version);
        }
    }
    detect(found, root, &Env::from_process());
}

#[cfg(test)]
mod tests;
