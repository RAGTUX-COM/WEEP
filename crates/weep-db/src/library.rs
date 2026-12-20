//! DuckDB's library, loaded at run time (the databases pack; compiled in,
//! DuckDB was some 49 MB of WEEP's binary). The `duckdb` crate is built
//! with `loadable-extension`, so each of its calls into DuckDB goes through
//! a table of function pointers; [`load`] finds a libduckdb of DuckDB 2.x,
//! fills that table from it by the functions' names (`duck_api.rs`) and
//! hands it to the bindings once a process. Until it has, no DuckDB
//! session opens: [`crate::session`] is the same code either way, and a
//! connect is answered with what was looked for and where
//! ([`ErrorKind::Missing`]).
//!
//! Where it is looked for, in this order (rule 4 of admission: WEEP
//! downloads nothing unasked):
//!
//! 1. The system's: on Linux the dynamic loader's own search by name
//!    (`LD_LIBRARY_PATH`, the cache, `/usr/lib`; never the current
//!    folder); on macOS the folders of `DYLD_LIBRARY_PATH`, then Homebrew's
//!    `/opt/homebrew/lib` and `/usr/local/lib`; on Windows the absolute
//!    folders of `PATH`. Every path but Linux's name is a whole one, so no
//!    library is ever taken from the folder WEEP was started in.
//! 2. The folder WEEP's own executable is in (a package may put it there).
//! 3. WEEP's own folder, `<folder>/duckdb/<VERSION>/`, where [`install`]
//!    puts the pinned release archive on the user's click, checked against
//!    its size and SHA-256 as weep-dap's adapters are.
//!
//! A library is taken only when it says it is DuckDB 2.x and has every
//! function of the table; one that is not is passed over and named in the
//! answer. What [`install`] sends: one HTTPS GET to install.duckdb.org
//! (DuckDB's own release storage, which the `duckdb` crate's pin names)
//! with WEEP's user agent, nothing else.

use crate::duck_api;
use crate::value::{Error, ErrorKind};
use duckdb::ffi::{duckdb_ext_api_v1, duckdb_extension_access, duckdb_extension_info};
use libloading::Library;
use sha2::{Digest, Sha256};
use std::ffi::{c_char, c_void, CStr};
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

/// The DuckDB the bindings are for, and the release [`install`] fetches.
pub const VERSION: &str = "2.0.1";

/// The major version a library must have: DuckDB keeps its C API's
/// functions within one.
const MAJOR: u32 = 2;

/// The library's file name on this system.
pub const FILE: &str = if cfg!(windows) {
    "duckdb.dll"
} else if cfg!(target_os = "macos") {
    "libduckdb.dylib"
} else {
    "libduckdb.so"
};

/// A library that was loaded: where, and what it says it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    /// Its path, or (Linux's system search) its file name.
    pub path: PathBuf,
    /// `v2.0.1`.
    pub version: String,
}

/// Why no library was loaded: the places looked in, and each library found
/// there that would not do, with why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Missing {
    pub refused: Vec<(PathBuf, String)>,
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "DuckDB is not installed: no {FILE} of DuckDB {MAJOR}.x was found on the system's \
             library path, beside WEEP or in WEEP's folder"
        )?;
        for (path, why) in &self.refused {
            write!(f, "\n{}: {why}", path.display())?;
        }
        Ok(())
    }
}

impl From<Missing> for Error {
    fn from(missing: Missing) -> Error {
        Error {
            message: missing.to_string(),
            kind: ErrorKind::Missing,
            ..Error::default()
        }
    }
}

/// WEEP's own folder for libraries, where [`install`] puts DuckDB's.
static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The library this process loaded, for as long as it runs.
static LOADED: OnceLock<Loaded> = OnceLock::new();

/// The table handed to the bindings, filled from the loaded library and
/// leaked: they keep its functions, not the table.
static API: AtomicPtr<duckdb_ext_api_v1> = AtomicPtr::new(std::ptr::null_mut());

/// One load at a time: two connects at once would both fill the table.
static LOADING: Mutex<()> = Mutex::new(());

/// Names WEEP's own folder for libraries (`libraries` in its config
/// folder): looked in last, and where [`install`] puts DuckDB's.
pub fn set_folder(folder: PathBuf) {
    *FOLDER.lock().unwrap_or_else(PoisonError::into_inner) = Some(folder);
}

fn own_folder() -> Option<PathBuf> {
    FOLDER
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// The library this process loaded, if one was.
pub fn loaded() -> Option<&'static Loaded> {
    LOADED.get()
}

/// DuckDB's library, loaded the first time a library is found and kept for
/// the process; until then each call looks again (an install in between is
/// found).
pub fn load() -> Result<&'static Loaded, Missing> {
    if let Some(loaded) = LOADED.get() {
        return Ok(loaded);
    }
    let _one = LOADING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(loaded) = LOADED.get() {
        return Ok(loaded);
    }
    let exe_folder = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let mut missing = Missing::default();
    for place in places(own_folder().as_deref(), exe_folder.as_deref()) {
        let (library, version) = match open(&place) {
            Ok(found) => found,
            Err(Refusal::Absent) => continue,
            Err(Refusal::Unfit(why)) => {
                missing.refused.push((place.shown(), why));
                continue;
            }
        };
        // SAFETY: the version is checked: the library's functions have the
        // signatures of 2.x's C API, which the table's types are.
        let table = unsafe { duck_api::table(&library) };
        let absent = absent_functions(&table);
        if let Some(first) = absent.first() {
            let why = format!(
                "it is DuckDB {version} without {} of the functions WEEP calls ({first} first)",
                absent.len()
            );
            missing.refused.push((place.shown(), why));
            continue;
        }
        API.store(Box::into_raw(Box::new(table)), Ordering::Release);
        let access = duckdb_extension_access {
            set_error: None,
            get_database: None,
            get_api: Some(api),
        };
        // SAFETY: `api` hands out the table just stored, filled from a
        // library that is never unloaded once taken (below).
        let taken = unsafe {
            duckdb::ffi::duckdb_rs_extension_api_init(std::ptr::null_mut(), &access, VERSION)
        };
        if taken != Ok(true) {
            missing.refused.push((
                place.shown(),
                "the bindings did not take its functions".into(),
            ));
            continue;
        }
        // Never unloaded: the bindings hold its functions from now on.
        std::mem::forget(library);
        return Ok(LOADED.get_or_init(|| Loaded {
            path: place.shown(),
            version,
        }));
    }
    Err(missing)
}

/// What the bindings ask for the table with.
unsafe extern "C" fn api(_info: duckdb_extension_info, _version: *const c_char) -> *const c_void {
    API.load(Ordering::Acquire).cast_const().cast()
}

/// The names of the table's functions the library does not have.
fn absent_functions(table: &duckdb_ext_api_v1) -> Vec<&'static str> {
    // SAFETY: the table is `NAMES.len()` function pointers in a row
    // (`duck_api`'s test), each an `Option` that is null for `None`.
    let words = unsafe {
        std::slice::from_raw_parts(
            (table as *const duckdb_ext_api_v1).cast::<usize>(),
            duck_api::NAMES.len(),
        )
    };
    words
        .iter()
        .zip(duck_api::NAMES)
        .filter(|(word, _)| **word == 0)
        .map(|(_, name)| *name)
        .collect()
}

/// A place a library may be.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    /// The dynamic loader's own search by file name (Linux).
    System,
    /// A whole path.
    File(PathBuf),
}

impl Place {
    fn shown(&self) -> PathBuf {
        match self {
            Place::System => PathBuf::from(FILE),
            Place::File(path) => path.clone(),
        }
    }
}

enum Refusal {
    /// Nothing there.
    Absent,
    /// A file that is no DuckDB of the right version, or would not load.
    Unfit(String),
}

/// The places looked in, in order ([module docs](self)).
fn places(own: Option<&Path>, exe_folder: Option<&Path>) -> Vec<Place> {
    let mut places = Vec::new();
    if cfg!(target_os = "macos") {
        let mut folders: Vec<PathBuf> = std::env::var_os("DYLD_LIBRARY_PATH")
            .map(|paths| std::env::split_paths(&paths).collect())
            .unwrap_or_default();
        folders.extend(["/opt/homebrew/lib", "/usr/local/lib"].map(PathBuf::from));
        places.extend(whole(folders));
    } else if cfg!(windows) {
        let folders = std::env::var_os("PATH")
            .map(|paths| std::env::split_paths(&paths).collect())
            .unwrap_or_default();
        places.extend(whole(folders));
    } else {
        places.push(Place::System);
    }
    if let Some(folder) = exe_folder {
        places.extend(whole(vec![folder.to_path_buf()]));
    }
    if let Some(own) = own {
        places.extend(whole(vec![installed_folder(own)]));
    }
    places.dedup();
    places
}

/// The library's file in each absolute folder; a relative one (`.`, an
/// empty entry of `PATH`) is the current folder's, and skipped.
fn whole(folders: Vec<PathBuf>) -> impl Iterator<Item = Place> {
    folders
        .into_iter()
        .filter(|folder| folder.is_absolute())
        .map(|folder| Place::File(folder.join(FILE)))
}

/// Loads the library at `place` and reads its version; refused unless it
/// is DuckDB [`MAJOR`].x.
fn open(place: &Place) -> Result<(Library, String), Refusal> {
    let library = match place {
        Place::File(path) if !path.is_file() => return Err(Refusal::Absent),
        // SAFETY: loading runs the library's initialisers; DuckDB's only
        // set up its own state.
        Place::File(path) => unsafe { Library::new(path) },
        Place::System => match unsafe { Library::new(FILE) } {
            // The loader found no file of the name (and not: one it found
            // lacks a library of its own, which is worth saying).
            Err(e) if not_found(&e.to_string()) => return Err(Refusal::Absent),
            other => other,
        },
    }
    .map_err(|e| Refusal::Unfit(format!("it would not load: {e}")))?;
    // SAFETY: the C API's `const char *duckdb_library_version(void)`, a
    // static string.
    let version = unsafe {
        let function = library
            .get::<unsafe extern "C" fn() -> *const c_char>(b"duckdb_library_version\0")
            .map_err(|_| Refusal::Unfit("it is not DuckDB".into()))?;
        let text = function();
        if text.is_null() {
            return Err(Refusal::Unfit("it gives no version".into()));
        }
        CStr::from_ptr(text).to_string_lossy().into_owned()
    };
    if !fits(&version) {
        return Err(Refusal::Unfit(format!(
            "it is DuckDB {version}, and WEEP needs {MAJOR}.x"
        )));
    }
    Ok((library, version))
}

/// Whether the loader's error is that no file of the name was found.
fn not_found(error: &str) -> bool {
    error.contains(&format!("{FILE}: cannot open shared object file"))
}

/// Whether a library of this version (`v2.0.1`, as DuckDB gives it) has
/// the functions the bindings call: the same major version.
fn fits(version: &str) -> bool {
    let digits = version.trim().trim_start_matches('v');
    digits
        .split('.')
        .next()
        .and_then(|major| major.parse::<u32>().ok())
        == Some(MAJOR)
}

// ---- installing ----------------------------------------------------------

/// DuckDB's release archive for one system: a flat `.tar.gz` holding the
/// library and its headers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// DuckDB's name for the system.
    pub platform: &'static str,
    pub url: &'static str,
    /// The archive's bytes and their SHA-256, in hex.
    pub size: u64,
    pub sha256: &'static str,
}

/// DuckDB 2.0.1's shared libraries (MIT), the release the `duckdb` crate
/// 1.20001.0 pins. Sizes and hashes are of the archives downloaded on
/// 2026-12-13.
pub const RELEASES: [Release; 5] = [
    Release {
        platform: "linux-amd64",
        url: "https://install.duckdb.org/v2.0.1/duckdb-shared-libs-linux-amd64.tar.gz",
        size: 28_207_066,
        sha256: "e25502612fed533a243b61f23a2a574daad030e7e88906222a5f0ab30d06769e",
    },
    Release {
        platform: "linux-arm64",
        url: "https://install.duckdb.org/v2.0.1/duckdb-shared-libs-linux-arm64.tar.gz",
        size: 26_068_127,
        sha256: "811e8b4d0226f5e531f583aadc798070ffb33b350e3823be563a2ebeb2c68593",
    },
    Release {
        platform: "osx-universal",
        url: "https://install.duckdb.org/v2.0.1/duckdb-shared-libs-osx-universal.tar.gz",
        size: 40_760_294,
        sha256: "9a4be5a2a31ad5bb8c92bf37f18d59b9c10a79b392d7848cabd6eb2e05837449",
    },
    Release {
        platform: "windows-amd64",
        url: "https://install.duckdb.org/v2.0.1/duckdb-shared-libs-windows-amd64.tar.gz",
        size: 20_136_584,
        sha256: "d51f23831423b82418ee1d5bae324484f9fbe4a2c2424fa5b6be3392453c62ce",
    },
    Release {
        platform: "windows-arm64",
        url: "https://install.duckdb.org/v2.0.1/duckdb-shared-libs-windows-arm64.tar.gz",
        size: 18_730_993,
        sha256: "8b5a2b23f78f96bcf8b22204629f02f6b49e08383717338c6b5f951874d1f09e",
    },
];

/// This system's release, where DuckDB publishes one.
pub fn release() -> Option<&'static Release> {
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "linux-amd64",
        ("linux", "aarch64") => "linux-arm64",
        ("macos", _) => "osx-universal",
        ("windows", "x86_64") => "windows-amd64",
        ("windows", "aarch64") => "windows-arm64",
        _ => return None,
    };
    RELEASES.iter().find(|r| r.platform == platform)
}

/// Where the release is unpacked in WEEP's folder `own`.
pub fn installed_folder(own: &Path) -> PathBuf {
    own.join("duckdb").join(VERSION)
}

/// The installed library in `own`, when it is there.
pub fn installed(own: &Path) -> Option<PathBuf> {
    let file = installed_folder(own).join(FILE);
    file.is_file().then_some(file)
}

/// What the user agent says ("weep/0.7.0").
const USER_AGENT: &str = concat!("weep/", env!("CARGO_PKG_VERSION"));

/// How long a download may take (estimate: some 30 MB on a slow line).
const DOWNLOAD_TIME: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// How old a partial folder must be before it counts as left by an unpack
/// that never finished (estimate, as weep-dap's).
const STALE_PARTIAL: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// One unpack at a time in this process (two windows' clicks).
static UNPACKING: Mutex<()> = Mutex::new(());

/// Downloads this system's release and unpacks it into `own` (WEEP's
/// folder for libraries); the library's path. Blocking: call it off the
/// main thread. The next connect finds it.
pub fn install(own: &Path) -> Result<PathBuf, String> {
    let release = release().ok_or("DuckDB publishes no library for this system")?;
    if let Some(file) = installed(own) {
        return Ok(file);
    }
    let bytes = download(release.url, release.size)?;
    unpack(release, &bytes, own)
}

/// The bytes at `url`, read up to one past `limit`.
pub fn download(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(DOWNLOAD_TIME))
        .user_agent(USER_AGENT)
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .with_config()
        .limit(limit.saturating_add(1))
        .reader()
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{url}: {e}"))?;
    Ok(bytes)
}

/// The bytes' SHA-256 in hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Checks `bytes` against the release's size and hash and unpacks them
/// into a folder beside the final one, moved into place only when the
/// library is there: a half-unpacked archive is never found installed.
pub fn unpack(release: &Release, bytes: &[u8], own: &Path) -> Result<PathBuf, String> {
    if bytes.len() as u64 != release.size {
        return Err(format!(
            "the download is {} bytes where DuckDB {VERSION}'s {} archive has {}",
            bytes.len(),
            release.platform,
            release.size
        ));
    }
    let hash = sha256_hex(bytes);
    if hash != release.sha256 {
        return Err(format!(
            "the download's SHA-256 is {hash} where DuckDB {VERSION}'s {} archive has {}",
            release.platform, release.sha256
        ));
    }
    let _one = UNPACKING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(file) = installed(own) {
        return Ok(file);
    }
    let folder = installed_folder(own);
    let parent = folder.parent().unwrap_or(own);
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    remove_stale_partials(parent);
    let partial = parent.join(partial_name());
    let unpacked = (|| -> Result<(), String> {
        std::fs::create_dir_all(&partial).map_err(|e| format!("{}: {e}", partial.display()))?;
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
        // `unpack` keeps every entry inside the folder (no `..`, no
        // absolute path, no link out of it).
        archive
            .unpack(&partial)
            .map_err(|e| format!("the archive did not unpack: {e}"))?;
        if !partial.join(FILE).is_file() {
            return Err(format!("the archive has no {FILE}"));
        }
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::rename(&partial, &folder).map_err(|e| format!("{}: {e}", folder.display()))
    })();
    if let Err(e) = unpacked {
        let _ = std::fs::remove_dir_all(&partial);
        return Err(e);
    }
    installed(own).ok_or_else(|| format!("the archive has no {FILE}"))
}

/// A partial folder's name no other unpack has.
fn partial_name() -> String {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!("{VERSION}.partial-{}-{n}-{nanos:x}", std::process::id())
}

/// Removes the partial folders an unpack left (a crash, a kill) once they
/// are [`STALE_PARTIAL`] old; a younger one may be another WEEP's.
fn remove_stale_partials(parent: &Path) {
    let prefix = format!("{VERSION}.partial-");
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

    fn pinned(bytes: &[u8]) -> Release {
        Release {
            platform: "test",
            url: "",
            size: bytes.len() as u64,
            sha256: Box::leak(sha256_hex(bytes).into_boxed_str()),
        }
    }

    #[test]
    fn a_checked_archive_is_unpacked_into_the_versions_folder() {
        let bytes = archive(&[(FILE, "library"), ("duckdb.h", "header")]);
        let release = pinned(&bytes);
        let own = tempfile::tempdir().unwrap();
        assert_eq!(installed(own.path()), None);
        let file = unpack(&release, &bytes, own.path()).unwrap();
        assert_eq!(file, own.path().join("duckdb").join(VERSION).join(FILE));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "library");
        assert_eq!(installed(own.path()), Some(file.clone()));
        // Again: what is there is kept.
        assert_eq!(unpack(&release, &bytes, own.path()), Ok(file));
        let left: Vec<_> = std::fs::read_dir(own.path().join("duckdb"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, vec![std::ffi::OsString::from(VERSION)]);
    }

    #[test]
    fn another_archive_is_refused_whole() {
        let bytes = archive(&[(FILE, "library")]);
        let own = tempfile::tempdir().unwrap();
        let mut wrong = pinned(&bytes);
        wrong.sha256 = "00";
        let e = unpack(&wrong, &bytes, own.path()).unwrap_err();
        assert!(e.contains("SHA-256"), "{e}");
        let mut short = pinned(&bytes);
        short.size += 1;
        let e = unpack(&short, &bytes, own.path()).unwrap_err();
        assert!(e.contains("bytes"), "{e}");
        let other = archive(&[("README", "no library")]);
        let e = unpack(&pinned(&other), &other, own.path()).unwrap_err();
        assert_eq!(e, format!("the archive has no {FILE}"));
        assert_eq!(installed(own.path()), None);
        assert!(std::fs::read_dir(own.path().join("duckdb"))
            .unwrap()
            .next()
            .is_none());
    }

    #[test]
    fn the_pins_are_duckdbs_release_for_each_system() {
        for release in &RELEASES {
            assert_eq!(
                release.url,
                format!(
                    "https://install.duckdb.org/v{VERSION}/duckdb-shared-libs-{}.tar.gz",
                    release.platform
                )
            );
            assert_eq!(release.sha256.len(), 64, "{}", release.platform);
            assert!(release.size > 1_000_000, "{}", release.platform);
        }
        if cfg!(any(
            all(
                target_os = "linux",
                any(target_arch = "x86_64", target_arch = "aarch64")
            ),
            target_os = "macos",
            all(
                windows,
                any(target_arch = "x86_64", target_arch = "aarch64")
            )
        )) {
            assert!(release().is_some());
        }
    }

    /// Every system's archive as DuckDB serves it now, against its pin
    /// (some 150 MB in all): only with `WEEP_TEST_DUCKDB_PINS=1`, for a
    /// bump of the pins.
    #[test]
    fn the_pins_are_the_archives_duckdb_serves() {
        if std::env::var_os("WEEP_TEST_DUCKDB_PINS").is_none_or(|v| v != "1") {
            eprintln!("skipped: WEEP_TEST_DUCKDB_PINS=1 downloads every system's archive");
            return;
        }
        let mut wrong = Vec::new();
        for release in &RELEASES {
            let bytes = download(release.url, 512 * 1024 * 1024).unwrap();
            let (size, hash) = (bytes.len() as u64, sha256_hex(&bytes));
            if (size, hash.as_str()) != (release.size, release.sha256) {
                wrong.push(format!("{}: size {size}, sha256 {hash}", release.platform));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn a_library_is_taken_only_of_the_same_major_version() {
        assert!(fits("v2.0.1"));
        assert!(fits("v2.3.0"));
        assert!(fits("2.0.0-dev12"));
        assert!(!fits("v1.5.2"));
        assert!(!fits("v3.0.0"));
        assert!(!fits("nonsense"));
    }

    #[test]
    fn the_places_are_the_systems_then_weeps_never_a_relative_one() {
        let own = Path::new(if cfg!(windows) {
            r"C:\weep\libraries"
        } else {
            "/weep/libraries"
        });
        let exe = Path::new(if cfg!(windows) {
            r"C:\Program Files\WEEP"
        } else {
            "/opt/weep"
        });
        let places = places(Some(own), Some(exe));
        let tail = [
            Place::File(exe.join(FILE)),
            Place::File(own.join("duckdb").join(VERSION).join(FILE)),
        ];
        assert!(places.ends_with(&tail), "{places:?}");
        if cfg!(target_os = "linux") {
            assert_eq!(places[0], Place::System);
        }
        if cfg!(target_os = "macos") {
            assert!(places.contains(&Place::File(PathBuf::from("/opt/homebrew/lib").join(FILE))));
        }
        for place in &places {
            if let Place::File(path) = place {
                assert!(path.is_absolute(), "{path:?}");
            }
        }
        let folders = vec![PathBuf::from("."), PathBuf::new(), PathBuf::from("lib")];
        assert_eq!(whole(folders).count(), 0);
    }

    #[test]
    fn a_missing_library_says_where_it_was_looked_for() {
        let missing = Missing {
            refused: vec![(
                PathBuf::from("/usr/lib").join(FILE),
                "it is DuckDB v1.5.2, and WEEP needs 2.x".into(),
            )],
        };
        let error = Error::from(missing);
        assert_eq!(error.kind, ErrorKind::Missing);
        assert_eq!(
            error.message,
            format!(
                "DuckDB is not installed: no {FILE} of DuckDB 2.x was found on the system's \
                 library path, beside WEEP or in WEEP's folder\n{}: it is DuckDB v1.5.2, and \
                 WEEP needs 2.x",
                PathBuf::from("/usr/lib").join(FILE).display()
            )
        );
        assert!(not_found(&format!(
            "{FILE}: cannot open shared object file: No such file or directory"
        )));
        assert!(!not_found(
            "libstdc++.so.6: cannot open shared object file: No such file or directory"
        ));
    }
}
