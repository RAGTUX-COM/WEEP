//! The .NET SDK (the C# and F# pack, `docs/csharp.md`, "Rung 1: the shared
//! .NET plumbing"): the environment every .NET process WEEP starts gets,
//! its servers, its formatters, the installs of its tools, its runs and, at
//! the later rungs, its builds, tests and debugger. Rung 2 made the SDK a
//! toolchain kind ([`sdk`], the owner's decision 7): an install chosen for
//! a workspace is the `DOTNET_ROOT` [`environment_at`] gives every .NET
//! process under it.
//!
//! What is set, and why (each checked against SDK 10.0.404 in nixpkgs):
//!
//! - `DOTNET_CLI_TELEMETRY_OPTOUT=1`: every `dotnet` command sends
//!   telemetry unless opted out ("The network").
//! - `DOTNET_NOLOGO=1`: no welcome banner in the first run's output, which
//!   WEEP reads.
//! - `DOTNET_CLI_WORKLOAD_UPDATE_NOTIFY_DISABLE=1`: no background check of
//!   the workload manifests (it reaches the network).
//! - `DOTNET_GENERATE_ASPNET_CERTIFICATE=false`: the first run otherwise
//!   makes an HTTPS development certificate in the user's store (seen: a
//!   `.pfx` under `~/.dotnet/corefx/cryptography/x509stores/my` and an
//!   `aspNetCertificateSentinel`, on a scratch home).
//! - `DOTNET_ADD_GLOBAL_TOOLS_TO_PATH=false`: the first run otherwise adds
//!   the global tools' folder to the user's `PATH` (seen: its
//!   `toolpath.sentinel`); WEEP installs nothing global.
//! - `DOTNET_SKIP_WORKLOAD_INTEGRITY_CHECK=true`: the first run's check of
//!   the installed workloads (read by the SDK's `dotnet.dll`).
//! - No `DOTNET_SKIP_FIRST_TIME_EXPERIENCE`: SDK 10 reads it nowhere (its
//!   name, in UTF-8 or UTF-16, is in none of the SDK's files); the three
//!   above are what is left of the first-run experience.
//! - `DOTNET_STARTUP_HOOKS` and `DOTNET_MODIFIABLE_ASSEMBLIES` are taken
//!   away when WEEP inherited them: Hot Reload is the `dotnet watch` row's,
//!   asked for, never armed by WEEP ("Environment notes from the live lane").
//! - `TMPDIR`, a short one of WEEP's own, where the inherited one is too
//!   long for .NET's Unix sockets ([`needs_short_temp`]), or gone: a WEEP
//!   started from a `nix-shell` that has exited inherits its removed
//!   folder, and MSBuild then fails ("MSB1025 ... FileNotFoundException").
//! - `DOTNET_ROOT`, where neither it nor an architecture's twin is set, as
//!   the install the `dotnet` on `PATH` is in: a tool's apphost (the shim
//!   `dotnet tool install` puts in a folder) does not look on `PATH`, and
//!   outside the default install folders it says "You must install .NET"
//!   without it (seen on NixOS).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

pub mod sdk;
pub use sdk::KIND;

/// The variables set on every .NET process, in order.
pub const SET: &[(&str, &str)] = &[
    ("DOTNET_CLI_TELEMETRY_OPTOUT", "1"),
    ("DOTNET_NOLOGO", "1"),
    ("DOTNET_CLI_WORKLOAD_UPDATE_NOTIFY_DISABLE", "1"),
    ("DOTNET_GENERATE_ASPNET_CERTIFICATE", "false"),
    ("DOTNET_ADD_GLOBAL_TOOLS_TO_PATH", "false"),
    ("DOTNET_SKIP_WORKLOAD_INTEGRITY_CHECK", "true"),
];

/// The variables taken away when inherited (Hot Reload's).
pub const REMOVED: &[&str] = &["DOTNET_STARTUP_HOOKS", "DOTNET_MODIFIABLE_ASSEMBLIES"];

/// The longest path, in bytes and without its terminating NUL, a Unix
/// socket may have: `sun_path` is 108 bytes on Linux, 104 on macOS. Checked
/// on Linux with a `NamedPipeServerStream` under ever longer names: 107
/// bytes was the last that worked, 108 threw .NET's "invalid length for
/// use with domain sockets".
pub const SOCKET_PATH_MAX: usize = if cfg!(target_os = "macos") { 103 } else { 107 };

/// The longest name a .NET process puts a socket under in its temporary
/// folder: the runtime's diagnostics socket
/// `dotnet-diagnostic-<pid>-<key>-socket` (made by every .NET process at
/// its start; seen as `dotnet-diagnostic-265259-24502467-socket`), with a
/// pid of up to 7 digits (Linux's `pid_max` is at most 4194304) and a key
/// (the process's start time in clock ticks) of up to 20: 18 + 7 + 1 + 20 +
/// 7 bytes. A named pipe, `CoreFxPipe_<name>`, is shorter where its name
/// is a GUID (Hot Reload's: 11 + 36 bytes). MSBuild's and the compiler
/// server's pipes are put in `/tmp` itself, whatever `TMPDIR` says.
pub const LONGEST_NAME: usize = 53;

/// Whether a .NET process given `tmpdir` (the inherited `TMPDIR`) as its
/// temporary folder would make a socket path longer than
/// [`SOCKET_PATH_MAX`]. .NET's temporary folder is `TMPDIR` with a `/` put
/// after it, or `/tmp/` where it is unset or empty (`Path.GetTempPath`).
/// Never on Windows, whose pipes are no files.
pub fn needs_short_temp(tmpdir: Option<&OsStr>) -> bool {
    if cfg!(windows) {
        return false;
    }
    let temp = tmpdir
        .filter(|t| !t.is_empty())
        .unwrap_or(OsStr::new("/tmp/"));
    let bytes = temp.as_encoded_bytes();
    let slash = usize::from(!bytes.ends_with(b"/"));
    bytes.len() + slash + LONGEST_NAME > SOCKET_PATH_MAX
}

/// Whether the inherited `TMPDIR` names no folder there is. A relative
/// one is the process's own folder's to say.
fn temp_is_gone(tmpdir: Option<&OsStr>) -> bool {
    tmpdir
        .filter(|t| !cfg!(windows) && !t.is_empty())
        .map(Path::new)
        .is_some_and(|t| t.is_absolute() && !t.is_dir())
}

/// The environment of every .NET process WEEP starts: each variable set,
/// or taken away with `None`. Variables of a chosen toolchain and of the
/// caller go after it and win. Knows no workspace: [`environment_at`]
/// is the one for a process started in a folder.
pub fn environment() -> Vec<(String, Option<String>)> {
    environment_from(
        |name| std::env::var_os(name),
        || crate::find_on("dotnet", std::env::var_os("PATH").as_deref()),
        short_temp,
        None,
    )
}

/// [`environment`] for a process started in `dir`: where the .NET SDK's
/// kind has an install chosen for the workspace holding it
/// ([`crate::activate`]), that install is its `DOTNET_ROOT` (and its
/// architecture's twin, where WEEP inherited one), whatever WEEP's own
/// environment says. A row's environment is applied after the toolchain's
/// variables, so it must say the same root as the toolchain does.
pub fn environment_at(dir: &Path) -> Vec<(String, Option<String>)> {
    let chosen = crate::active_of(sdk::ID, dir).and_then(|t| t.home);
    environment_from(
        |name| std::env::var_os(name),
        || crate::find_on("dotnet", std::env::var_os("PATH").as_deref()),
        short_temp,
        chosen,
    )
}

/// [`environment`] applied to a command.
pub fn apply(command: &mut std::process::Command) {
    for (name, value) in environment() {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
}

/// [`environment`] from an inherited environment (`var`), the `dotnet` on
/// `PATH` and the short temporary folder, each asked for only when needed,
/// and the install root `chosen` for the workspace, which wins.
pub fn environment_from(
    var: impl Fn(&str) -> Option<OsString>,
    dotnet_on_path: impl FnOnce() -> Option<PathBuf>,
    short: impl FnOnce() -> Option<PathBuf>,
    chosen: Option<PathBuf>,
) -> Vec<(String, Option<String>)> {
    let mut env: Vec<(String, Option<String>)> = SET
        .iter()
        .map(|(name, value)| (name.to_string(), Some(value.to_string())))
        .collect();
    for name in REMOVED {
        if var(name).is_some() {
            env.push((name.to_string(), None));
        }
    }
    let tmpdir = var("TMPDIR");
    let gone = temp_is_gone(tmpdir.as_deref());
    if gone || needs_short_temp(tmpdir.as_deref()) {
        match short().and_then(|dir| dir.into_os_string().into_string().ok()) {
            Some(dir) => env.push(("TMPDIR".into(), Some(dir))),
            None if gone => eprintln!(
                "weep: .NET: TMPDIR names no folder and none could be made in /tmp; MSBuild may fail"
            ),
            None => eprintln!(
                "weep: .NET: TMPDIR is too long for .NET's sockets (more than {} bytes with their names) \
                 and no short folder could be made in /tmp; its pipes may fail",
                SOCKET_PATH_MAX
            ),
        }
    }
    if let Some(root) = chosen.and_then(|r| r.into_os_string().into_string().ok()) {
        env.push(("DOTNET_ROOT".into(), Some(root.clone())));
        if var(root_of_arch()).is_some_and(|v| !v.is_empty()) {
            env.push((root_of_arch().into(), Some(root)));
        }
        return env;
    }
    let rooted = ["DOTNET_ROOT", root_of_arch()]
        .iter()
        .any(|name| var(name).is_some_and(|v| !v.is_empty()));
    if !rooted {
        if let Some(root) = dotnet_on_path().and_then(|dotnet| install_root(&dotnet)) {
            if let Ok(root) = root.into_os_string().into_string() {
                env.push(("DOTNET_ROOT".into(), Some(root)));
            }
        }
    }
    env
}

/// The architecture's own `DOTNET_ROOT_<ARCH>`, which an apphost reads
/// before `DOTNET_ROOT`.
pub(crate) fn root_of_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86" => "DOTNET_ROOT_X86",
        "aarch64" => "DOTNET_ROOT_ARM64",
        _ => "DOTNET_ROOT_X64",
    }
}

/// The install a `dotnet` program is in: its folder, links followed, when
/// it holds the host resolver (`host/fxr`); a `dotnet` that is a script
/// of a wrapper elsewhere gives none, but for Homebrew's on macOS: its
/// `bin/dotnet` is a script that starts the one in the `libexec` beside
/// `bin` with that folder as `DOTNET_ROOT`.
pub fn install_root(dotnet: &Path) -> Option<PathBuf> {
    let real = canonical(dotnet).ok()?;
    let folder = real.parent()?;
    let holds_host = |folder: &Path| folder.join("host").join("fxr").is_dir();
    if holds_host(folder) {
        return Some(folder.to_path_buf());
    }
    if cfg!(target_os = "macos") && folder.ends_with("bin") {
        let libexec = folder.with_file_name("libexec");
        return holds_host(&libexec).then_some(libexec);
    }
    None
}

/// `path` with its links resolved, as a .NET process takes a path: on
/// Windows without the `\\?\` that `canonicalize` puts in front
/// (`\\?\C:\…` as `C:\…`, `\\?\UNC\server\share` as `\\server\share`).
/// .NET reads a `DOTNET_ROOT` of that form as no folder: MSBuild then
/// loads no project in FsAutoComplete, roslyn-ls or csharp-ls, and F#'s
/// scripts fail with "Invalid URI: The hostname could not be parsed"
/// (seen, SDK 11.0.101 on Windows 11).
pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    let real = std::fs::canonicalize(path)?;
    Ok(without_verbatim(real))
}

/// A Windows path without its verbatim prefix where it has a plain form;
/// any other path as it is.
pub fn without_verbatim(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path,
    }
}

/// WEEP's own short temporary folder for .NET processes, `/tmp/weep-<uid>`,
/// made once a run, private to the user (mode 0700, owned by the user and
/// no link, else refused: `/tmp` is everyone's).
pub(crate) fn short_temp() -> Option<PathBuf> {
    static SHORT: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    SHORT.get_or_init(make_short_temp).clone()
}

#[cfg(unix)]
fn make_short_temp() -> Option<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    // SAFETY: getuid has no preconditions and cannot fail.
    let uid = unsafe { libc::getuid() };
    let dir = PathBuf::from(format!("/tmp/weep-{uid}"));
    match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return None,
    }
    let meta = std::fs::symlink_metadata(&dir).ok()?;
    let private = meta.is_dir() && meta.uid() == uid && meta.mode() & 0o077 == 0;
    private.then_some(dir)
}

#[cfg(not(unix))]
fn make_short_temp() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_verbatim_path_loses_its_prefix() {
        let plain = |p: &str| without_verbatim(PathBuf::from(p)).display().to_string();
        assert_eq!(
            plain(r"\\?\C:\Program Files\dotnet"),
            r"C:\Program Files\dotnet"
        );
        assert_eq!(
            plain(r"\\?\UNC\server\share\dotnet"),
            r"\\server\share\dotnet"
        );
        assert_eq!(plain(r"\\?\Volume{x}\dotnet"), r"\\?\Volume{x}\dotnet");
        assert_eq!(plain("/usr/share/dotnet"), "/usr/share/dotnet");
    }

    /// The root a `dotnet` on `PATH` gives is one .NET reads: no `\\?\`.
    #[cfg(windows)]
    #[test]
    fn dotnet_root_is_never_verbatim() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("dotnet x");
        std::fs::create_dir_all(install.join("host").join("fxr")).unwrap();
        let dotnet = install.join("dotnet.exe");
        std::fs::write(&dotnet, "").unwrap();
        let root = install_root(&dotnet).unwrap();
        assert!(!root.display().to_string().starts_with(r"\\?\"), "{root:?}");
        assert!(root.join("host").is_dir());
    }

    fn env_of(
        vars: &[(&str, &str)],
        dotnet: Option<PathBuf>,
        short: Option<&str>,
    ) -> Vec<(String, Option<String>)> {
        let vars: Vec<(String, OsString)> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), OsString::from(v)))
            .collect();
        environment_from(
            |name| vars.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()),
            || dotnet,
            || short.map(PathBuf::from),
            None,
        )
    }

    fn get<'a>(env: &'a [(String, Option<String>)], name: &str) -> Option<&'a Option<String>> {
        env.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }

    #[test]
    fn every_dotnet_process_is_quiet_and_offline_by_its_variables() {
        let env = env_of(&[("TMPDIR", "/tmp")], None, None);
        for (name, value) in SET {
            assert_eq!(get(&env, name), Some(&Some(value.to_string())), "{name}");
        }
        // Nothing of Hot Reload is set, and nothing taken that was not there.
        assert!(env.iter().all(|(k, _)| !k.contains("STARTUP_HOOKS")));
        assert!(env.iter().all(|(k, _)| k != "TMPDIR" && k != "DOTNET_ROOT"));
        // Inherited, they are taken away.
        let env = env_of(
            &[
                ("DOTNET_STARTUP_HOOKS", "/x/hook.dll"),
                ("DOTNET_MODIFIABLE_ASSEMBLIES", "debug"),
            ],
            None,
            None,
        );
        assert_eq!(get(&env, "DOTNET_STARTUP_HOOKS"), Some(&None));
        assert_eq!(get(&env, "DOTNET_MODIFIABLE_ASSEMBLIES"), Some(&None));
    }

    #[cfg(not(windows))]
    #[test]
    fn a_temporary_folder_too_long_for_dotnets_sockets_is_replaced() {
        // The longest that still fits: the folder, its `/`, the longest name.
        let room = SOCKET_PATH_MAX - LONGEST_NAME;
        let fits = format!("/{}", "a".repeat(room - 2));
        assert_eq!(fits.len() + 1 + LONGEST_NAME, SOCKET_PATH_MAX);
        assert!(!needs_short_temp(Some(OsStr::new(&fits))));
        // A trailing `/` is not counted twice.
        assert!(!needs_short_temp(Some(OsStr::new(&format!("{fits}/")))));
        let over = format!("{fits}a");
        assert!(needs_short_temp(Some(OsStr::new(&over))));
        // Unset or empty: `/tmp/`.
        assert!(!needs_short_temp(None));
        assert!(!needs_short_temp(Some(OsStr::new(""))));
        // The live probe's scratch folder and this lane's are too long.
        let scratch = "/tmp/claude-1000/s/753892580949/scratchpad/dotnet-tools/tA";
        assert!(needs_short_temp(Some(OsStr::new(scratch))));

        let env = env_of(&[("TMPDIR", &over)], None, Some("/tmp/weep-1000"));
        assert_eq!(get(&env, "TMPDIR"), Some(&Some("/tmp/weep-1000".into())));
        let env = env_of(&[("TMPDIR", "/tmp")], None, Some("/tmp/weep-1000"));
        assert_eq!(get(&env, "TMPDIR"), None);
        // One that is gone (an exited nix-shell's) is replaced too.
        let dir = tempfile::tempdir().unwrap();
        let there = dir.path().to_str().unwrap().to_string();
        assert!(!temp_is_gone(Some(OsStr::new(&there))));
        drop(dir);
        assert!(temp_is_gone(Some(OsStr::new(&there))));
        assert!(!temp_is_gone(None) && !temp_is_gone(Some(OsStr::new(""))));
        let env = env_of(&[("TMPDIR", &there)], None, Some("/tmp/weep-1000"));
        assert_eq!(get(&env, "TMPDIR"), Some(&Some("/tmp/weep-1000".into())));
        // No short folder could be made: the inherited one stays.
        let env = env_of(&[("TMPDIR", &over)], None, None);
        assert_eq!(get(&env, "TMPDIR"), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_short_folder_is_private_and_short() {
        let Some(dir) = short_temp() else {
            return; // a machine whose /tmp cannot be written
        };
        assert!(!needs_short_temp(Some(dir.as_os_str())));
        use std::os::unix::fs::MetadataExt;
        assert_eq!(std::fs::metadata(&dir).unwrap().mode() & 0o777, 0o700);
    }

    #[test]
    fn dotnet_root_is_the_install_of_the_dotnet_on_path_when_unset() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("dotnet-10");
        std::fs::create_dir_all(install.join("host").join("fxr")).unwrap();
        let dotnet = install.join("dotnet");
        std::fs::write(&dotnet, "").unwrap();
        let root = canonical(&install).unwrap();
        let root = root.to_str().unwrap().to_string();
        let env = env_of(&[], Some(dotnet.clone()), None);
        assert_eq!(get(&env, "DOTNET_ROOT"), Some(&Some(root.clone())));
        // Through a link, as a distribution's `/usr/bin/dotnet` is.
        #[cfg(unix)]
        {
            let link = dir.path().join("bin-dotnet");
            std::os::unix::fs::symlink(&dotnet, &link).unwrap();
            let env = env_of(&[], Some(link), None);
            assert_eq!(get(&env, "DOTNET_ROOT"), Some(&Some(root)));
        }
        // The user's own wins; a `dotnet` that is no install root gives none.
        let env = env_of(
            &[("DOTNET_ROOT", "/opt/dotnet")],
            Some(dotnet.clone()),
            None,
        );
        assert_eq!(get(&env, "DOTNET_ROOT"), None);
        let env = env_of(&[(root_of_arch(), "/opt/dotnet")], Some(dotnet), None);
        assert_eq!(get(&env, "DOTNET_ROOT"), None);
        let lone = dir.path().join("lone-dotnet");
        std::fs::write(&lone, "").unwrap();
        assert_eq!(get(&env_of(&[], Some(lone), None), "DOTNET_ROOT"), None);
    }
    /// Rung 2: an install chosen for the workspace is every .NET process's
    /// `DOTNET_ROOT` there, over the user's own and the `PATH`'s, so a
    /// server's row environment, applied after the toolchain's variables,
    /// keeps the choice; elsewhere nothing changes.
    #[test]
    fn the_chosen_install_is_dotnet_root_under_its_workspace() {
        let vars = [("DOTNET_ROOT", "/opt/user"), (root_of_arch(), "/opt/arch")];
        let vars: Vec<(String, OsString)> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), OsString::from(v)))
            .collect();
        let env = environment_from(
            |name| vars.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()),
            || None,
            || None,
            Some(PathBuf::from("/chosen/dotnet")),
        );
        assert_eq!(
            get(&env, "DOTNET_ROOT"),
            Some(&Some("/chosen/dotnet".into()))
        );
        assert_eq!(
            get(&env, root_of_arch()),
            Some(&Some("/chosen/dotnet".into()))
        );
        for (name, value) in SET {
            assert_eq!(get(&env, name), Some(&Some(value.to_string())));
        }

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("ws");
        let chosen = crate::Toolchain {
            kind: sdk::ID,
            key: "/chosen/dotnet".into(),
            home: Some(PathBuf::from("/chosen/dotnet")),
            ..crate::Toolchain::default()
        };
        crate::activate(&root, sdk::ID, Some(chosen));
        let inside = environment_at(&root.join("src"));
        assert_eq!(
            get(&inside, "DOTNET_ROOT"),
            Some(&Some("/chosen/dotnet".into()))
        );
        let outside = environment_at(dir.path());
        assert_ne!(
            get(&outside, "DOTNET_ROOT"),
            Some(&Some("/chosen/dotnet".into()))
        );
        crate::deactivate(&root);
    }
}
