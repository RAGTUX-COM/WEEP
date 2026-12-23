//! The .NET SDK as WEEP's fourth toolchain kind (the C# and F# pack's rung
//! 2, the owner's decision 7, `docs/csharp.md` "Rung 2: run"). Its choice
//! is an **install root**, the folder of a `dotnet` host with its
//! `host/fxr`: which SDK of that install runs is the host's own to pick
//! from the workspace's `global.json` (`sdk.version`, `rollForward`), which
//! WEEP never restates, and WEEP never downloads an SDK.
//!
//! - **Found** (files alone, no process): the install of the `dotnet` on
//!   `PATH` (links followed, as a distribution's `/usr/bin/dotnet` and
//!   nixpkgs' wrapper are), `DOTNET_ROOT` and its architecture's twin, the
//!   user's `~/.dotnet` (`dotnet-install.sh`'s default), the platform's
//!   usual folders, and Fleet's `dotnet.dotnetCli` ("One or more .NET CLI
//!   tools, specified as a full path to the executable"), read by the app
//!   through [`Kind::list_key`] with [`from_folder`], which takes the
//!   executable or its folder.
//! - **Detected**: the install of the `dotnet` on `PATH` (what a bare
//!   `dotnet` runs), else the first found. The kind does not follow a pin
//!   ([`Kind::follows_pin`] false): with nothing chosen WEEP changes
//!   nothing, and every .NET process gets the install of the `dotnet` on
//!   `PATH` as `DOTNET_ROOT` from [`super::environment`], as before.
//! - **Probed** ([`probe`], on Smart Mode or the selector): `dotnet
//!   --version` in the workspace's root, which `global.json` steers, is
//!   the version the item shows; `dotnet --list-sdks` names what the
//!   install has. Both under WEEP's .NET environment, with a timeout.
//!   A `global.json` no SDK of the install satisfies makes the host fail
//!   with "Requested SDK version: <v>" (seen, SDK 10.0.404): that version
//!   is the discovery's [`Discovery::missing`], said with its install line
//!   ([`install`]); nothing is downloaded.
//! - **Chosen**: its root first on `PATH` and as `DOTNET_ROOT` for every
//!   process under the workspace ([`crate::resolve`]), and handed to
//!   [`super::environment_at`], which the servers' and the formatters'
//!   rows apply after the toolchain's variables, so they keep it.

use crate::{Discovery, Kind, Toolchain};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// The kind's id: the `kind` of a `toolchains` entry, the language rows'
/// `toolchain`.
pub const ID: &str = "dotnet";

pub const KIND: Kind = Kind {
    id: ID,
    name: ".NET",
    // C# and F# (rule 4: a solution or a project alone brings none).
    extensions: &["cs", "csx", "fs", "fsi", "fsx", "fsscript"],
    discover,
    from_folder,
    probe,
    // `dotnet` has no command-line form that names its own install.
    opt_out: |_, _| false,
    programs: &["dotnet"],
    install,
    // "Select .NET SDK...", "Add .NET SDK..." (WEEP's words: Fleet's .NET
    // selector was not seen; an estimate).
    noun: "SDK",
    list_key: Some("dotnet.dotnetCli"),
    // The host reads `global.json` itself.
    follows_pin: false,
    program_keys: &[],
    terminal_key: None,
    run_paths_key: None,
};

/// How long a probe may take: a first `dotnet` run on a cold disk is slow
/// (an estimate; Python's is 5 s).
const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// The line that installs an SDK version `global.json` asks for: Microsoft's
/// install scripts (recalled form; WEEP runs neither).
pub fn install(version: &str) -> String {
    format!(
        "dotnet-install.sh --version {version} (or, on Windows: dotnet-install.ps1 -Version {version})"
    )
}

/// The host's file name.
fn exe() -> &'static str {
    if cfg!(windows) {
        "dotnet.exe"
    } else {
        "dotnet"
    }
}

/// What discovery reads of the process's environment, given for tests.
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub path: Option<OsString>,
    /// `DOTNET_ROOT`, then its architecture's twin, when set.
    pub roots: Vec<PathBuf>,
    pub home: Option<PathBuf>,
    /// The platform's usual install folders.
    pub folders: Vec<PathBuf>,
}

impl Env {
    pub fn from_process() -> Env {
        let var = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let roots = ["DOTNET_ROOT", super::root_of_arch()]
            .iter()
            .filter_map(|name| var(name))
            .collect();
        Env {
            path: std::env::var_os("PATH"),
            roots,
            home: crate::home(),
            folders: usual_folders(&var),
        }
    }
}

/// Where the platform's installers put the SDK: Microsoft's packages and
/// the distributions' (`/usr/share/dotnet`, `/usr/lib/dotnet`,
/// `/usr/lib64/dotnet`), a tarball's usual place (`/opt/dotnet`), macOS's
/// installer (`/usr/local/share/dotnet`) and Homebrew's formulas
/// ([`homebrew_installs`]), Windows' (`Program Files\dotnet`) and `dotnet-install.ps1`'s (`%LOCALAPPDATA%\Microsoft\dotnet`).
fn usual_folders(var: &dyn Fn(&str) -> Option<PathBuf>) -> Vec<PathBuf> {
    if cfg!(windows) {
        ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
            .iter()
            .filter_map(|v| var(v).map(|p| p.join("dotnet")))
            .chain(var("LOCALAPPDATA").map(|p| p.join("Microsoft").join("dotnet")))
            .collect()
    } else if cfg!(target_os = "macos") {
        let mut out = vec![PathBuf::from("/usr/local/share/dotnet")];
        for opt in ["/opt/homebrew/opt", "/usr/local/opt"] {
            out.extend(homebrew_installs(Path::new(opt)));
        }
        out
    } else {
        [
            "/usr/share/dotnet",
            "/usr/lib/dotnet",
            "/usr/lib64/dotnet",
            "/opt/dotnet",
        ]
        .iter()
        .map(PathBuf::from)
        .collect()
    }
}

/// The installs of Homebrew's formulas under its `opt`: `dotnet`, then the
/// versioned ones, newest first (`dotnet@9`, linked nowhere on `PATH`), each
/// with its host in the formula's `libexec`.
fn homebrew_installs(opt: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(opt) else {
        return Vec::new();
    };
    let mut found: Vec<(std::cmp::Reverse<u32>, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let version = match name.strip_prefix("dotnet")? {
                "" => u32::MAX,
                rest => rest.strip_prefix('@')?.parse().ok()?,
            };
            Some((std::cmp::Reverse(version), e.path().join("libexec")))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, folder)| folder).collect()
}

/// The SDK versions an install holds by its files: the folders of its
/// `sdk` named by a version that hold the SDK's `dotnet.dll`, newest last.
pub fn sdks_in(root: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root.join("sdk")) else {
        return Vec::new();
    };
    let mut found: Vec<(Vec<u64>, String)> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().join("dotnet.dll").is_file())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let release = name.split('-').next()?;
            let parts: Option<Vec<u64>> = release.split('.').map(|p| p.parse().ok()).collect();
            Some((parts.filter(|p| p.len() == 3)?, name))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, name)| name).collect()
}

/// The install at `root`, when it is one: its host and its `host/fxr`.
fn installation(root: &Path) -> Option<Toolchain> {
    let dotnet = root.join(exe());
    if !dotnet.is_file() || !root.join("host").join("fxr").is_dir() {
        return None;
    }
    let root = super::canonical(root).unwrap_or_else(|_| root.to_path_buf());
    let dotnet = root.join(exe());
    let sdks = sdks_in(&root);
    let name = match sdks.is_empty() {
        true => format!("{} (no SDK)", crate::tilde(&root)),
        false => format!("{} (SDK {})", crate::tilde(&root), sdks.join(", ")),
    };
    let key = root.display().to_string();
    Some(Toolchain {
        kind: ID,
        key,
        name,
        short: KIND.name.into(),
        // What the host resolves for the workspace: only the probe knows.
        version: None,
        source: String::new(),
        home: Some(root.clone()),
        tools: vec![("dotnet".into(), dotnet)],
        path: vec![root.clone()],
        env: vec![("DOTNET_ROOT".into(), root.display().to_string())],
        tag: None,
        project: None,
    })
}

/// An install named by its folder or by its `dotnet` (Fleet's
/// `dotnet.dotnetCli` names "the executable"; a link is followed to its
/// install, as a distribution's `/usr/bin/dotnet` is one).
pub fn from_folder(path: &Path) -> Option<Toolchain> {
    if path.is_file() {
        let root = super::install_root(path)?;
        return installation(&root);
    }
    installation(path)
}

pub fn discover(root: &Path) -> Discovery {
    discover_in(root, &Env::from_process())
}

/// [`discover`] against a given environment.
pub fn discover_in(_root: &Path, env: &Env) -> Discovery {
    let mut out = Discovery::default();
    let on_path =
        crate::find_on("dotnet", env.path.as_deref()).and_then(|d| super::install_root(&d));
    let mut candidates: Vec<(PathBuf, String)> = Vec::new();
    if let Some(root) = &on_path {
        candidates.push((root.clone(), "PATH".into()));
    }
    for root in &env.roots {
        candidates.push((root.clone(), "DOTNET_ROOT".into()));
    }
    if let Some(home) = &env.home {
        candidates.push((home.join(".dotnet"), "~/.dotnet".into()));
    }
    for folder in &env.folders {
        candidates.push((folder.clone(), crate::tilde(folder)));
    }
    for (root, source) in candidates {
        let Some(mut t) = installation(&root) else {
            continue;
        };
        if out.find(&t.key).is_some() {
            continue;
        }
        t.source = source;
        out.toolchains.push(t);
    }
    if let Some(first) = out.toolchains.first() {
        let from_path = first.source == "PATH";
        out.detected = Some(first.key.clone());
        out.reason = Some(if from_path { "PATH" } else { "found" }.into());
    }
    out
}

/// What a `dotnet` said when asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probed {
    /// `--version` in the workspace: the SDK the host resolves there.
    pub version: Option<String>,
    /// The SDK version `global.json` asks for when no SDK satisfies it.
    pub requested: Option<String>,
    /// `--list-sdks`: the versions the install has.
    pub sdks: Vec<String>,
}

/// The variables a probe of the install at `root` runs with: WEEP's .NET
/// environment with the install as its root.
fn probe_environment(root: Option<&Path>) -> Vec<(String, Option<String>)> {
    super::environment_from(
        |name| std::env::var_os(name),
        || crate::find_on("dotnet", std::env::var_os("PATH").as_deref()),
        super::short_temp,
        root.map(Path::to_path_buf),
    )
}

/// Runs `dotnet <args>` in `dir` with stdin closed: its exit's success
/// and its output (standard output, then standard error); `None` past the
/// timeout (the process killed) or when it does not start.
fn run(dotnet: &Path, args: &[&str], dir: &Path, root: Option<&Path>) -> Option<(bool, String)> {
    use std::io::Read;
    let mut command = std::process::Command::new(dotnet);
    command
        .args(args)
        .current_dir(if dir.is_dir() { dir } else { Path::new(".") })
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in probe_environment(root) {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    crate::no_window(&mut command);
    let mut child = command.spawn().ok()?;
    // The pipes are read beside the wait, so a long answer cannot block it.
    let mut out = child.stdout.take()?;
    let mut err = child.stderr.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = (&mut out).take(64 * 1024).read_to_string(&mut text);
        let mut more = String::new();
        let _ = (&mut err).take(64 * 1024).read_to_string(&mut more);
        text.push_str(&more);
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
    Some((status.success(), text))
}

/// Asks the install's `dotnet` in `dir` for its version and its SDKs.
pub fn probe_program(dotnet: &Path, dir: &Path, root: Option<&Path>) -> Probed {
    let mut probed = Probed::default();
    match run(dotnet, &["--version"], dir, root) {
        Some((true, text)) => {
            probed.version = text
                .lines()
                .map(str::trim)
                .find(|l| l.chars().next().is_some_and(|c| c.is_ascii_digit()))
                .map(str::to_string);
        }
        Some((false, text)) => probed.requested = requested_version(&text),
        None => {}
    }
    if let Some((true, text)) = run(dotnet, &["--list-sdks"], dir, root) {
        probed.sdks = listed_sdks(&text);
    }
    probed
}

/// The version in the host's "Requested SDK version: <v>" (its words when
/// `global.json` asks for an SDK it lacks; seen with SDK 10.0.404).
pub fn requested_version(text: &str) -> Option<String> {
    text.lines()
        .find_map(|l| l.trim().strip_prefix("Requested SDK version:"))
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// `--list-sdks`' versions: `10.0.404 [/usr/share/dotnet/sdk]` a line.
pub fn listed_sdks(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter(|v| v.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .map(str::to_string)
        .collect()
}

/// Asks each install, in the workspace's root, which SDK it resolves
/// there; a `global.json` none of them satisfies is the discovery's
/// missing version.
pub fn probe(root: &Path, found: &mut Discovery) {
    let mut requested = None;
    let mut any = false;
    for t in &mut found.toolchains {
        let Some(dotnet) = t.tool("dotnet").map(Path::to_path_buf) else {
            continue;
        };
        let said = probe_program(&dotnet, root, t.home.as_deref());
        if !said.sdks.is_empty() {
            let home = t.home.as_deref().map(crate::tilde).unwrap_or_default();
            t.name = format!("{home} (SDK {})", said.sdks.join(", "));
        }
        any |= said.version.is_some();
        t.version = said.version;
        requested = requested.or(said.requested);
    }
    found.missing = None;
    if !any {
        if let Some(version) = requested {
            found.missing = Some(version);
            found.reason = Some("global.json".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake install: the host, `host/fxr`, and an `sdk` folder per version.
    fn install_at(root: &Path, sdks: &[&str]) {
        std::fs::create_dir_all(root.join("host").join("fxr").join("10.0.0")).unwrap();
        std::fs::write(root.join(exe()), "").unwrap();
        for v in sdks {
            let dir = root.join("sdk").join(v);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("dotnet.dll"), "").unwrap();
        }
    }

    fn canonical(p: &Path) -> String {
        crate::dotnet::canonical(p).unwrap().display().to_string()
    }

    #[test]
    fn installs_are_found_on_path_in_dotnet_root_at_home_and_in_the_usual_folders() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let (system, user, home, usual) = (
            d.join("usr/share/dotnet"),
            d.join("custom"),
            d.join("home"),
            d.join("opt/dotnet"),
        );
        install_at(&system, &["8.0.100", "10.0.404", "9.0.100-rc.1"]);
        install_at(&user, &["10.0.100"]);
        install_at(&home.join(".dotnet"), &[]);
        install_at(&usual, &["9.0.300"]);
        // A folder with a `dotnet` and no `host/fxr` is no install.
        std::fs::create_dir_all(d.join("bin")).unwrap();
        let bin = d.join("bin");
        #[cfg(unix)]
        std::os::unix::fs::symlink(system.join("dotnet"), bin.join("dotnet")).unwrap();
        #[cfg(not(unix))]
        std::fs::copy(system.join(exe()), bin.join(exe())).unwrap();
        let env = Env {
            path: Some(bin.clone().into_os_string()),
            roots: vec![user.clone()],
            home: Some(home.clone()),
            // The PATH's again, found once.
            folders: vec![usual.clone(), system.clone(), d.join("absent")],
        };
        let found = discover_in(d, &env);
        let keys: Vec<&str> = found.toolchains.iter().map(|t| t.key.as_str()).collect();
        #[cfg(unix)]
        {
            assert_eq!(
                keys,
                [
                    canonical(&system),
                    canonical(&user),
                    canonical(&home.join(".dotnet")),
                    canonical(&usual)
                ]
            );
            let first = &found.toolchains[0];
            assert_eq!(first.source, "PATH");
            assert_eq!(found.detected.as_deref(), Some(keys[0]));
            assert_eq!(found.reason.as_deref(), Some("PATH"));
            // Its SDKs from its files, newest last, a preview's folder too.
            assert!(first
                .name
                .ends_with("(SDK 8.0.100, 9.0.100-rc.1, 10.0.404)"));
            // What a process under the choice gets.
            assert_eq!(
                first.tool("dotnet"),
                Some(Path::new(&keys[0]).join("dotnet").as_path())
            );
            assert_eq!(first.path, vec![PathBuf::from(keys[0])]);
            assert_eq!(first.env, vec![("DOTNET_ROOT".into(), keys[0].to_string())]);
            // The version is the host's answer, not a file's.
            assert_eq!(first.version, None);
            assert_eq!(found.toolchains[1].source, "DOTNET_ROOT");
            assert!(found.toolchains[2].name.ends_with("(no SDK)"));
        }
        let _ = keys;
        // Nothing on PATH: the first found is detected.
        let found = discover_in(
            d,
            &Env {
                path: None,
                ..env.clone()
            },
        );
        assert_eq!(found.toolchains[0].source, "DOTNET_ROOT");
        assert_eq!(found.reason.as_deref(), Some("found"));
        assert!(discover_in(d, &Env::default()).toolchains.is_empty());
    }

    /// Homebrew's formulas: the SDK in `libexec`, and the `dotnet` it links
    /// onto `PATH` a script in the formula's `bin`, which stands for that SDK.
    #[cfg(target_os = "macos")]
    #[test]
    fn homebrews_installs_are_found_in_opt_and_behind_its_script() {
        let dir = tempfile::tempdir().unwrap();
        let (opt, bin) = (dir.path().join("opt"), dir.path().join("bin"));
        std::fs::create_dir_all(&opt).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        for (formula, version) in [
            ("dotnet", "11.0.1"),
            ("dotnet@8", "8.0.1"),
            ("dotnet@10", "10.0.1"),
        ] {
            let keg = dir.path().join("Cellar").join(formula).join(version);
            install_at(&keg.join("libexec"), &["1.0.100"]);
            std::fs::create_dir_all(keg.join("bin")).unwrap();
            std::fs::write(keg.join("bin/dotnet"), "#!/bin/bash\n").unwrap();
            std::os::unix::fs::symlink(&keg, opt.join(formula)).unwrap();
        }
        // Another formula whose name begins the same is none.
        std::fs::create_dir_all(opt.join("dotnet-other/libexec")).unwrap();
        let folders = homebrew_installs(&opt);
        let of = |formula: &str| opt.join(formula).join("libexec");
        assert_eq!(folders, [of("dotnet"), of("dotnet@10"), of("dotnet@8")]);
        assert!(homebrew_installs(&dir.path().join("absent")).is_empty());

        std::os::unix::fs::symlink(opt.join("dotnet/bin/dotnet"), bin.join("dotnet")).unwrap();
        let env = Env {
            path: Some(bin.clone().into_os_string()),
            folders,
            ..Env::default()
        };
        let found = discover_in(dir.path(), &env);
        assert_eq!(found.toolchains.len(), 3, "{:?}", found.toolchains);
        assert_eq!(found.toolchains[0].key, canonical(&of("dotnet")));
        assert_eq!(found.toolchains[0].source, "PATH");
        let named = from_folder(&bin.join("dotnet")).unwrap();
        assert_eq!(named.key, found.toolchains[0].key);
    }

    #[test]
    fn an_install_is_named_by_its_folder_or_its_executable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("dotnet");
        install_at(&root, &["10.0.404"]);
        let key = canonical(&root);
        assert_eq!(from_folder(&root).unwrap().key, key);
        assert_eq!(from_folder(&root.join(exe())).unwrap().key, key);
        assert!(from_folder(dir.path()).is_none());
        assert!(from_folder(&dir.path().join("none")).is_none());
    }

    #[test]
    fn the_hosts_words_are_read() {
        let failed = "A compatible .NET SDK was not found.\n\nRequested SDK version: 99.0.100\nglobal.json file: /w/global.json\n";
        assert_eq!(requested_version(failed).as_deref(), Some("99.0.100"));
        assert_eq!(requested_version("10.0.404\n"), None);
        let list = "8.0.100 [/usr/share/dotnet/sdk]\n10.0.404 [/usr/share/dotnet/sdk]\n";
        assert_eq!(listed_sdks(list), ["8.0.100", "10.0.404"]);
        assert!(install("99.0.100").starts_with("dotnet-install.sh --version 99.0.100"));
    }

    /// The probe against the real SDK (`nix-shell -p dotnet-sdk_10`),
    /// skipped without a `dotnet` on `PATH`: the version the host resolves
    /// in the workspace, its SDKs, and a `global.json` asking for one it
    /// lacks said as missing.
    #[test]
    fn the_real_sdk_is_probed_in_the_workspace() {
        let found = discover(Path::new("."));
        let Some(t) = found.toolchains.iter().find(|t| t.source == "PATH") else {
            eprintln!("skipped: no dotnet install on PATH");
            return;
        };
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if std::env::var_os("DOTNET_CLI_HOME").is_none() {
            eprintln!("skipped: set a scratch DOTNET_CLI_HOME (and HOME) to run against the SDK");
            return;
        }
        let _ = home;
        let dir = tempfile::tempdir().unwrap();
        let mut one = Discovery {
            toolchains: vec![t.clone()],
            detected: Some(t.key.clone()),
            ..Discovery::default()
        };
        probe(dir.path(), &mut one);
        let version = one.toolchains[0]
            .version
            .clone()
            .expect("dotnet --version answered");
        assert!(
            version.chars().next().unwrap().is_ascii_digit(),
            "{version}"
        );
        assert!(
            one.toolchains[0].name.contains(&version),
            "{}",
            one.toolchains[0].name
        );
        assert_eq!(one.missing, None);
        std::fs::write(
            dir.path().join("global.json"),
            r#"{"sdk": {"version": "99.0.100"}}"#,
        )
        .unwrap();
        probe(dir.path(), &mut one);
        assert_eq!(one.toolchains[0].version, None);
        assert_eq!(one.missing.as_deref(), Some("99.0.100"));
        assert_eq!(one.reason.as_deref(), Some("global.json"));
    }
}
