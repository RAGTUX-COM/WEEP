//! An adapter that comes as a release archive (web pack,
//! `docs/web/debug.md`): vscode-js-debug publishes its DAP server on
//! GitHub as `js-debug-dap-v<version>.tar.gz`; netcoredbg (the C# and F#
//! pack's rung 4, `docs/csharp.md`) its builds for each system as
//! `netcoredbg-<system>.tar.gz`, Windows' as a `.zip`; java-debug (the Java
//! and Kotlin pack's rung 4) its JDT LS plugin as one jar on Maven Central,
//! kept as it comes ([`Release::whole`]). WEEP downloads nothing
//! unasked (rule 4 of admission): [`install`] runs only on the user's
//! click, fetches the one pinned archive, checks its size and SHA-256
//! against the values written here, and unpacks it into WEEP's own
//! adapters folder, `<folder>/<adapter>/<version>/`. Nothing is ever
//! updated there: a newer adapter is a newer WEEP with a newer pin.
//!
//! What is sent: one HTTPS GET to github.com (which redirects to its
//! release storage) with WEEP's user agent, nothing else.
//!
//! An adapter that comes through a package manager or a language's own
//! installer instead (the Python pack's debugpy through uv or pip, the Go
//! pack's Delve through `go install` with `GOBIN` set) is a
//! [`PackageInstall`]: the tool's own line and variables, run on the same
//! click into the same folder, its network the tool's. [`release`] and
//! [`package_install`] say which way an adapter comes; one comes one way
//! only. (A language server's install, gopls' `go install` among them, is
//! `weep-lsp`'s `servers::install_command`, the same shape for servers.)

use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// A pinned release archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// The adapter's name ([`crate::JS_DEBUG`]).
    pub adapter: &'static str,
    pub version: &'static str,
    pub url: &'static str,
    /// The archive's bytes and their SHA-256, in hex.
    pub size: u64,
    pub sha256: &'static str,
    /// The file the archive must hold, relative to where it is unpacked.
    pub entry: &'static str,
    /// The archive is a `.zip`, not a `.tar.gz`.
    pub zip: bool,
    /// The download is no archive but the entry file itself, kept whole
    /// (java-debug's jar, which is a zip the server reads as it is).
    pub whole: bool,
}

/// vscode-js-debug's DAP server (MIT), 1.117.0: the version nixpkgs
/// carried when the lane was built, the one `tests/js.rs` ran against.
/// The size and hash are of the archive downloaded on 2026-12-08.
pub const JS_DEBUG_RELEASE: Release = Release {
    adapter: crate::JS_DEBUG,
    version: "1.117.0",
    url: "https://github.com/microsoft/vscode-js-debug/releases/download/v1.117.0/js-debug-dap-v1.117.0.tar.gz",
    size: 1_216_795,
    sha256: "ad8d04ede9d4b75cc290fd5438a65047a06f786d04f604b6112485b36f090772",
    entry: "js-debug/src/dapDebugServer.js",
    zip: false,
    whole: false,
};

/// java-debug's JDT LS plugin (Microsoft's Java Debug Server, EPL-1.0 by
/// its jar's manifest; the Java and Kotlin pack's rung 4, `docs/java.md`):
/// the newest release on Maven Central, whose own SHA-1 file the download
/// matched on 2026-12-22. (nixpkgs' VS Code extension carries 0.53.2,
/// which is on neither Maven Central nor GitHub's releases.) One jar for
/// every system.
pub const JAVA_DEBUG_RELEASE: Release = Release {
    adapter: crate::JAVA_DEBUG,
    version: "0.53.1",
    url: "https://repo1.maven.org/maven2/com/microsoft/java/com.microsoft.java.debug.plugin/0.53.1/com.microsoft.java.debug.plugin-0.53.1.jar",
    size: 2_960_556,
    sha256: "4f4778d452a6a0665536f43ce4e32403a24be6593336b80dc85a322912859e24",
    entry: "com.microsoft.java.debug.plugin-0.53.1.jar",
    zip: false,
    whole: true,
};

/// netcoredbg (MIT, Samsung's), 3.1.3-1062: the version nixpkgs carries,
/// the one `tests/dotnet.rs` ran against. One archive for each system it
/// is built for; the sizes and hashes are those GitHub lists for the
/// release's assets, and the Linux x64 and Windows archives downloaded on
/// 2026-12-22 had them. macOS on Apple silicon has a build since 3.2.0-1092
/// (2026-06, a `.zip`), whose download had GitHub's hash and which ran
/// `tests/dotnet.rs` on 2026-12-22; that release has none for an Intel Mac,
/// which keeps 3.1.3's. There is none for Windows on Arm.
pub const NETCOREDBG_RELEASES: [(&str, &str, Release); 5] = [
    (
        "linux",
        "x86_64",
        Release {
            adapter: crate::NETCOREDBG,
            version: "3.1.3-1062",
            url: "https://github.com/Samsung/netcoredbg/releases/download/3.1.3-1062/netcoredbg-linux-amd64.tar.gz",
            size: 3_496_193,
            sha256: "3814341c028c81ff7eea03ac316ad92e9ad7d705d2a00e3e3df269cdc241c763",
            entry: "netcoredbg/netcoredbg",
            zip: false,
            whole: false,
        },
    ),
    (
        "linux",
        "aarch64",
        Release {
            adapter: crate::NETCOREDBG,
            version: "3.1.3-1062",
            url: "https://github.com/Samsung/netcoredbg/releases/download/3.1.3-1062/netcoredbg-linux-arm64.tar.gz",
            size: 3_407_437,
            sha256: "fc9efb691a53932a7fac4b9f67af68ad0c2a4cbe59cb2c1a3c44c64959df2ba4",
            entry: "netcoredbg/netcoredbg",
            zip: false,
            whole: false,
        },
    ),
    (
        "macos",
        "x86_64",
        Release {
            adapter: crate::NETCOREDBG,
            version: "3.1.3-1062",
            url: "https://github.com/Samsung/netcoredbg/releases/download/3.1.3-1062/netcoredbg-osx-amd64.tar.gz",
            size: 3_479_468,
            sha256: "49459b066836b6a452f418501d7ecab57bcd7e60d8464faac21ff70b496b8634",
            entry: "netcoredbg/netcoredbg",
            zip: false,
            whole: false,
        },
    ),
    (
        "macos",
        "aarch64",
        Release {
            adapter: crate::NETCOREDBG,
            version: "3.2.0-1092",
            url: "https://github.com/Samsung/netcoredbg/releases/download/3.2.0-1092/netcoredbg-osx-arm64.zip",
            size: 3_389_504,
            sha256: "f4fa33b3ff874910cc184b4bb3b9c56d0abdf5c6521cee0b144d7c6e4a6e59ea",
            entry: "netcoredbg/netcoredbg",
            zip: true,
            whole: false,
        },
    ),
    (
        "windows",
        "x86_64",
        Release {
            adapter: crate::NETCOREDBG,
            version: "3.1.3-1062",
            url: "https://github.com/Samsung/netcoredbg/releases/download/3.1.3-1062/netcoredbg-win64.zip",
            size: 3_475_639,
            sha256: "c67ae052e0bcb9ce37000f261e2d397a0d5b6615cafe30c868239a78598dfb37",
            entry: "netcoredbg/netcoredbg.exe",
            zip: true,
            whole: false,
        },
    ),
];

/// netcoredbg's release for this system, when it has one.
pub fn netcoredbg_release() -> Option<&'static Release> {
    netcoredbg_release_for(std::env::consts::OS, std::env::consts::ARCH)
}

/// netcoredbg's release for a system (`std::env::consts`' names).
pub fn netcoredbg_release_for(os: &str, arch: &str) -> Option<&'static Release> {
    NETCOREDBG_RELEASES
        .iter()
        .find(|(o, a, _)| *o == os && *a == arch)
        .map(|(_, _, r)| r)
}

/// The release WEEP can install for an adapter, when it has one.
pub fn release(adapter: &str) -> Option<&'static Release> {
    match adapter {
        crate::JS_DEBUG => Some(&JS_DEBUG_RELEASE),
        crate::NETCOREDBG => netcoredbg_release(),
        crate::JAVA_DEBUG => Some(&JAVA_DEBUG_RELEASE),
        _ => None,
    }
}

/// An adapter installed through a package manager into WEEP's own folder
/// (the Python pack: debugpy through uv or pip): the line the user's click
/// runs, once. Nothing is updated afterwards: a debugpy in the folder is
/// used as it is until the user removes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageInstall {
    pub adapter: &'static str,
    /// The package manager (`uv`, or the interpreter running pip).
    pub program: PathBuf,
    pub args: Vec<String>,
    /// Each variable set, or taken away with `None` (Delve's: `GOBIN` the
    /// folder, `GOTOOLCHAIN=local`, no `GOFLAGS`, `GOWORK=off`); none for
    /// debugpy's.
    pub env: Vec<(String, Option<String>)>,
    /// The folder it installs into, made first and run in, so that no
    /// project's configuration (a `uv.toml`, a `pip.conf` of a folder)
    /// chooses where the adapter comes from; the user's own still does.
    pub folder: PathBuf,
}

impl PackageInstall {
    /// The line as a notification shows it.
    pub fn display(&self) -> String {
        let program = self
            .program
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        format!("{program} {}", self.args.join(" "))
    }

    /// Runs the line, blocking; the manager's own last lines when it
    /// fails. Run on the user's click alone.
    pub fn run(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.folder)
            .map_err(|e| format!("{}: {e}", self.folder.display()))?;
        let mut cmd = std::process::Command::new(&self.program);
        cmd.args(&self.args)
            .current_dir(&self.folder)
            .stdin(std::process::Stdio::null());
        for (k, v) in &self.env {
            match v {
                Some(v) => cmd.env(k, v),
                None => cmd.env_remove(k),
            };
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(crate::client::CREATE_NO_WINDOW);
        }
        let out = cmd
            .output()
            .map_err(|e| format!("{}: {e}", self.program.display()))?;
        if out.status.success() {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&out.stderr);
        let tail: Vec<&str> = text.lines().rev().take(6).collect();
        Err(tail.into_iter().rev().collect::<Vec<_>>().join("\n"))
    }
}

/// The package manager's install of the adapter `adapter` into WEEP's own
/// folder `own` for a debuggee in `dir`, where the adapter comes so and is
/// not there yet. `None` for an adapter that comes otherwise (a pinned
/// release, [`release`]) or when nothing could install it.
pub fn package_install(adapter: &str, dir: &Path, own: &Path) -> Option<PackageInstall> {
    match adapter {
        crate::DEBUGPY if !crate::python::installed_in(own) => {
            crate::python::install_command(dir, own)
        }
        crate::DLV if crate::adapters::find_in(crate::DLV, Some(own)).is_none() => {
            crate::go::install_command(own, dir)
        }
        _ => None,
    }
}

/// What the user agent says ("weep/0.4.2").
pub const USER_AGENT: &str = concat!("weep/", env!("CARGO_PKG_VERSION"));

/// The most an archive may be (estimate: ten times js-debug's, four
/// times netcoredbg's).
const SIZE_LIMIT: u64 = 16 * 1024 * 1024;

/// How old a partial folder must be before it counts as left by an
/// unpack that never finished (estimate: an unpack takes under a second).
const STALE_PARTIAL: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// One unpack at a time in this process: two clicks (two windows) on the
/// same release would otherwise move folders under each other.
static UNPACKING: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl Release {
    /// Where the release is unpacked in WEEP's adapters folder `own`.
    pub fn folder(&self, own: &Path) -> PathBuf {
        own.join(self.adapter).join(self.version)
    }

    /// The release's entry file in `own`, when it is installed.
    pub fn installed(&self, own: &Path) -> Option<PathBuf> {
        let entry = self.folder(own).join(self.entry);
        entry.is_file().then_some(entry)
    }
}

/// Downloads the release and unpacks it into `own`; the entry file's
/// path. Blocking: call it off the main thread.
pub fn install(release: &Release, own: &Path) -> Result<PathBuf, String> {
    if let Some(entry) = release.installed(own) {
        return Ok(entry);
    }
    let bytes = download(release.url)?;
    unpack(release, &bytes, own)
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(120)))
        .user_agent(USER_AGENT)
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(SIZE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{url}: {e}"))?;
    Ok(bytes)
}

/// The archive's SHA-256 in hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Checks `bytes` against the release's size and hash and unpacks them
/// into a folder beside the final one, moved into place only when the
/// entry file is there: a half-unpacked archive is never found installed.
pub fn unpack(release: &Release, bytes: &[u8], own: &Path) -> Result<PathBuf, String> {
    if bytes.len() as u64 != release.size {
        return Err(format!(
            "the download is {} bytes where {} {} has {}",
            bytes.len(),
            release.adapter,
            release.version,
            release.size
        ));
    }
    let hash = sha256_hex(bytes);
    if hash != release.sha256 {
        return Err(format!(
            "the download's SHA-256 is {hash} where {} {} has {}",
            release.adapter, release.version, release.sha256
        ));
    }
    let _one = UNPACKING.lock().unwrap_or_else(|e| e.into_inner());
    // Another click got there first.
    if let Some(entry) = release.installed(own) {
        return Ok(entry);
    }
    let folder = release.folder(own);
    let parent = folder.parent().unwrap_or(own);
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    remove_stale_partials(parent, release.version);
    let partial = parent.join(partial_name(release.version));
    let unpacked = (|| -> Result<(), String> {
        std::fs::create_dir_all(&partial).map_err(|e| format!("{}: {e}", partial.display()))?;
        if release.whole {
            // The file itself, as it was checked.
            let entry = partial.join(release.entry);
            std::fs::write(&entry, bytes).map_err(|e| format!("{}: {e}", entry.display()))?;
        } else if release.zip {
            // `extract` keeps every entry inside the folder too (an entry
            // whose name leaves it refuses the archive).
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
                .map_err(|e| format!("the archive did not unpack: {e}"))?;
            archive
                .extract(&partial)
                .map_err(|e| format!("the archive did not unpack: {e}"))?;
        } else {
            let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
            // `unpack` keeps every entry inside the folder (no `..`, no
            // absolute path, no link out of it).
            archive
                .unpack(&partial)
                .map_err(|e| format!("the archive did not unpack: {e}"))?;
        }
        if !partial.join(release.entry).is_file() {
            return Err(format!("the archive has no {}", release.entry));
        }
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::rename(&partial, &folder).map_err(|e| format!("{}: {e}", folder.display()))
    })();
    if let Err(e) = unpacked {
        let _ = std::fs::remove_dir_all(&partial);
        return Err(e);
    }
    release
        .installed(own)
        .ok_or_else(|| format!("the archive has no {}", release.entry))
}

/// A partial folder's name no other unpack has: the version, this
/// process, a count and the clock.
fn partial_name(version: &str) -> String {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!("{version}.partial-{}-{n}-{nanos:x}", std::process::id())
}

/// Removes the partial folders of `version` an unpack left (a crash, a
/// kill) once they are [`STALE_PARTIAL`] old; a younger one may be
/// another WEEP's unpack under way.
fn remove_stale_partials(parent: &Path, version: &str) {
    let prefix = format!("{version}.partial-");
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(&prefix) {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= STALE_PARTIAL);
        if old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `.tar.gz` holding `files`.
    fn archive(files: &[(&str, &str)]) -> Vec<u8> {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        for (path, text) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, path, text.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    fn pinned(bytes: &[u8], hash: &'static str) -> Release {
        Release {
            adapter: "x-debug",
            version: "1.0.0",
            url: "",
            size: bytes.len() as u64,
            sha256: hash,
            entry: "x/src/server.js",
            zip: false,
            whole: false,
        }
    }

    /// A `.zip` holding `files`.
    fn zip_archive(files: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (path, text) in files {
            zip.start_file(*path, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_zip_release_is_unpacked_the_same_way() {
        let bytes = zip_archive(&[("x/x.exe", "MZ"), ("x/LICENSE", "MIT")]);
        let hash: &'static str = Box::leak(sha256_hex(&bytes).into_boxed_str());
        let release = Release {
            entry: "x/x.exe",
            zip: true,
            ..pinned(&bytes, hash)
        };
        let own = tempfile::tempdir().unwrap();
        let entry = unpack(&release, &bytes, own.path()).unwrap();
        assert_eq!(entry, own.path().join("x-debug/1.0.0/x/x.exe"));
        assert_eq!(std::fs::read_to_string(&entry).unwrap(), "MZ");
        // A tar.gz said to be a zip is refused whole.
        let tar = archive(&[("x/x.exe", "MZ")]);
        let hash: &'static str = Box::leak(sha256_hex(&tar).into_boxed_str());
        let other = tempfile::tempdir().unwrap();
        let wrong = Release {
            entry: "x/x.exe",
            zip: true,
            ..pinned(&tar, hash)
        };
        let e = unpack(&wrong, &tar, other.path()).unwrap_err();
        assert!(e.starts_with("the archive did not unpack"), "{e}");
    }

    #[cfg(unix)]
    #[test]
    fn an_unpacked_program_can_run() {
        use std::os::unix::fs::PermissionsExt;
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        let mut header = tar::Header::new_gnu();
        header.set_size(2);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, "x/prog", &b"#!"[..]).unwrap();
        let bytes = tar.into_inner().unwrap().finish().unwrap();
        let hash: &'static str = Box::leak(sha256_hex(&bytes).into_boxed_str());
        let release = Release {
            entry: "x/prog",
            ..pinned(&bytes, hash)
        };
        let own = tempfile::tempdir().unwrap();
        let entry = unpack(&release, &bytes, own.path()).unwrap();
        let mode = std::fs::metadata(&entry).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "{mode:o}");

        // A zip's too (netcoredbg's for Apple silicon).
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
        zip.start_file("x/prog", options).unwrap();
        std::io::Write::write_all(&mut zip, b"#!").unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let hash: &'static str = Box::leak(sha256_hex(&bytes).into_boxed_str());
        let release = Release {
            entry: "x/prog",
            zip: true,
            ..pinned(&bytes, hash)
        };
        let own = tempfile::tempdir().unwrap();
        let entry = unpack(&release, &bytes, own.path()).unwrap();
        let mode = std::fs::metadata(&entry).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "{mode:o}");
    }

    #[test]
    fn a_checked_archive_is_unpacked_into_its_versions_folder() {
        let bytes = archive(&[("x/src/server.js", "// server"), ("x/LICENSE", "MIT")]);
        let hash: &'static str = Box::leak(sha256_hex(&bytes).into_boxed_str());
        let release = pinned(&bytes, hash);
        let own = tempfile::tempdir().unwrap();
        assert_eq!(release.installed(own.path()), None);
        let entry = unpack(&release, &bytes, own.path()).unwrap();
        assert_eq!(entry, own.path().join("x-debug/1.0.0/x/src/server.js"));
        assert_eq!(std::fs::read_to_string(&entry).unwrap(), "// server");
        assert_eq!(release.installed(own.path()), Some(entry));
        // Nothing half-made is left beside it.
        let left: Vec<_> = std::fs::read_dir(own.path().join("x-debug"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, vec![std::ffi::OsString::from("1.0.0")]);
    }

    #[test]
    fn another_archive_is_refused_whole() {
        let bytes = archive(&[("x/src/server.js", "// server")]);
        let own = tempfile::tempdir().unwrap();
        // Another hash.
        let wrong = pinned(&bytes, "00");
        let e = unpack(&wrong, &bytes, own.path()).unwrap_err();
        assert!(e.contains("SHA-256"), "{e}");
        // Another size.
        let hash: &'static str = Box::leak(sha256_hex(&bytes).into_boxed_str());
        let mut short = pinned(&bytes, hash);
        short.size += 1;
        let e = unpack(&short, &bytes, own.path()).unwrap_err();
        assert!(e.contains("bytes"), "{e}");
        // The right bytes without the entry file.
        let other = archive(&[("x/README", "no server")]);
        let hash: &'static str = Box::leak(sha256_hex(&other).into_boxed_str());
        let e = unpack(&pinned(&other, hash), &other, own.path()).unwrap_err();
        assert_eq!(e, "the archive has no x/src/server.js");
        assert!(std::fs::read_dir(own.path())
            .unwrap()
            .flatten()
            .all(|e| std::fs::read_dir(e.path()).unwrap().next().is_none()));
    }

    #[test]
    fn two_unpacks_at_once_both_end_installed() {
        let bytes = archive(&[("x/src/server.js", "// server")]);
        let hash: &'static str = Box::leak(sha256_hex(&bytes).into_boxed_str());
        let release = pinned(&bytes, hash);
        let own = tempfile::tempdir().unwrap();
        // An old partial left by a crash, and a young one (another WEEP's).
        let parent = own.path().join("x-debug");
        let old = parent.join("1.0.0.partial-1");
        let young = parent.join("1.0.0.partial-2");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&young).unwrap();
        // (A folder's time is set through a handle Windows does not open.)
        #[cfg(unix)]
        std::fs::File::open(&old)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - STALE_PARTIAL * 2)
            .unwrap();
        let entries: Vec<PathBuf> = std::thread::scope(|s| {
            let a = s.spawn(|| unpack(&release, &bytes, own.path()));
            let b = s.spawn(|| unpack(&release, &bytes, own.path()));
            [a.join().unwrap(), b.join().unwrap()]
                .into_iter()
                .map(Result::unwrap)
                .collect()
        });
        assert_eq!(entries[0], entries[1]);
        assert!(entries[0].is_file());
        assert!(young.exists());
        #[cfg(unix)]
        assert!(!old.exists());
        assert_ne!(partial_name("1.0.0"), partial_name("1.0.0"));
    }

    #[test]
    fn the_pin_is_js_debugs() {
        let r = release(crate::JS_DEBUG).unwrap();
        assert!(r
            .url
            .ends_with(&format!("js-debug-dap-v{}.tar.gz", r.version)));
        assert!(r
            .url
            .starts_with("https://github.com/microsoft/vscode-js-debug/releases/"));
        assert_eq!(r.sha256.len(), 64);
        assert_eq!(release(crate::LLDB_DAP), None);
    }

    #[test]
    fn a_whole_file_is_kept_as_it_came() {
        let bytes = zip_archive(&[("META-INF/MANIFEST.MF", "Bundle-Version: 1")]);
        let hash: &'static str = Box::leak(sha256_hex(&bytes).into_boxed_str());
        let release = Release {
            entry: "x-1.0.0.jar",
            whole: true,
            ..pinned(&bytes, hash)
        };
        let own = tempfile::tempdir().unwrap();
        let entry = unpack(&release, &bytes, own.path()).unwrap();
        assert_eq!(entry, own.path().join("x-debug/1.0.0/x-1.0.0.jar"));
        assert_eq!(std::fs::read(&entry).unwrap(), bytes);
        assert_eq!(release.installed(own.path()), Some(entry));
        // Checked first all the same.
        let e = unpack(
            &pinned(&bytes, "00"),
            &bytes,
            tempfile::tempdir().unwrap().path(),
        );
        assert!(e.unwrap_err().contains("SHA-256"));
    }

    #[test]
    fn the_pin_of_java_debug_is_maven_centrals_jar() {
        let r = release(crate::JAVA_DEBUG).unwrap();
        assert!(r.whole && !r.zip);
        assert!(r
            .url
            .starts_with("https://repo1.maven.org/maven2/com/microsoft/java/"));
        assert!(r.url.ends_with(&format!("/{}/{}", r.version, r.entry)));
        assert_eq!(r.sha256.len(), 64);
        assert!(r.size < SIZE_LIMIT);
    }

    #[test]
    fn netcoredbgs_pins_are_one_a_system() {
        for (os, arch, r) in &NETCOREDBG_RELEASES {
            assert_eq!(r.adapter, crate::NETCOREDBG);
            assert!(r.url.starts_with(&format!(
                "https://github.com/Samsung/netcoredbg/releases/download/{}/netcoredbg-",
                r.version
            )));
            assert_eq!(r.sha256.len(), 64);
            assert_eq!(r.zip, r.url.ends_with(".zip"));
            assert_eq!(r.entry.ends_with(".exe"), *os == "windows");
            assert!(r.size < SIZE_LIMIT);
            assert_eq!(netcoredbg_release_for(os, arch), Some(r));
        }
        // Windows on Arm has none.
        assert_eq!(netcoredbg_release_for("windows", "aarch64"), None);
        assert_eq!(release(crate::NETCOREDBG), netcoredbg_release());
    }
}
