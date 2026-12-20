//! A pack from the index installed, on the user's click: the archive
//! downloaded, checked against its entry's size and SHA-256 before anything
//! is unpacked (as `weep-dap`'s `install` checks js-debug's), then put
//! through `weep_pack::install`'s path (unpacked into a hidden folder of
//! `packs/`, an entry escaping it refusing the archive, checked by the
//! caller's check, moved into place). The archive's `pack.toml` must be the
//! entry's: the id, the version, the world and the capabilities the user
//! read in the Plugins tab before clicking. It is installed off.

use crate::{get, Entry, Gate, MAX_ARCHIVE};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;
use weep_pack::install::Installed;
use weep_pack::{Checked, Manifest};

/// The archive's SHA-256 in lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Whether `bytes` are the entry's archive: its size first, then its hash.
pub fn verify(entry: &Entry, bytes: &[u8]) -> Result<(), String> {
    let pin = &entry.archive;
    if bytes.len() as u64 != pin.size {
        return Err(format!(
            "the download is {} bytes where the index has {} for {} {}",
            bytes.len(),
            pin.size,
            entry.id,
            entry.version
        ));
    }
    let hash = sha256_hex(bytes);
    if hash != pin.sha256 {
        return Err(format!(
            "the download's SHA-256 is {hash} where the index has {} for {} {}",
            pin.sha256, entry.id, entry.version
        ));
    }
    Ok(())
}

/// Downloads the entry's archive and checks it ([`verify`]). At most the
/// pinned size is read (one byte more says it is longer). Blocking.
pub fn download(entry: &Entry, timeout: Duration) -> Result<Vec<u8>, String> {
    let bytes = get(
        &entry.archive.url,
        timeout,
        entry.archive.size.min(MAX_ARCHIVE),
    )
    .map_err(|e| {
        if e.ends_with("bytes") {
            format!(
                "the download is longer than the {} bytes the index has for {} {}",
                entry.archive.size, entry.id, entry.version
            )
        } else {
            e
        }
    })?;
    verify(entry, &bytes)?;
    Ok(bytes)
}

/// The version of pack `id` installed in `user_dir`, `Some("")` when its
/// folder has no readable manifest; `None` when it is not installed.
pub fn installed_version(user_dir: &Path, id: &str) -> Option<String> {
    let folder = user_dir.join(id);
    if !folder.exists() {
        return None;
    }
    Some(
        std::fs::read_to_string(folder.join(weep_pack::layout::MANIFEST))
            .ok()
            .and_then(|t| Manifest::parse(&t).ok())
            .map(|m| m.version)
            .unwrap_or_default(),
    )
}

/// What in the staged pack is not what the entry says, each a reason.
pub fn unlike_entry(folder: &Path, entry: &Entry) -> Vec<String> {
    let manifest = std::fs::read_to_string(folder.join(weep_pack::layout::MANIFEST))
        .map_err(|e| e.to_string())
        .and_then(|t| Manifest::parse(&t));
    let Ok(m) = manifest else {
        // The check says what is wrong with it.
        return Vec::new();
    };
    let mut out = Vec::new();
    if m.id != entry.id {
        out.push(format!(
            "the archive holds the pack {} where the index lists {}",
            m.id, entry.id
        ));
    }
    if m.version != entry.version {
        out.push(format!(
            "the archive holds version {} where the index lists {}",
            m.version, entry.version
        ));
    }
    if m.world != entry.world {
        out.push(format!(
            "the archive's world is {} where the index says {}",
            m.world.as_deref().unwrap_or("none"),
            entry.world.as_deref().unwrap_or("none")
        ));
    }
    if m.capabilities != entry.capabilities {
        out.push("the archive asks for other capabilities than the index shows".into());
    }
    out
}

/// Installs `entry` into `user_dir` (`packs/` in WEEP's config folder):
/// refused with the gate off, and when the same version of its id is
/// installed already, before anything is downloaded. Another version
/// installed is updated in place by `weep_pack::install` once the download
/// is checked ([`Installed::updated`], `replaced`, `widens`: the caller
/// keeps it on or off, or off when it asks for more). `check` decides
/// whether the staged folder may go in (the app's `pack_host::check_full`).
/// Blocking: call it off the main thread. `Err` holds every reason; nothing
/// is left behind either way, and a failed update leaves the installed
/// version as it was.
pub fn install(
    gate: &Gate,
    entry: &Entry,
    user_dir: &Path,
    check: &dyn Fn(&Path) -> Checked,
    timeout: Duration,
) -> Result<Installed, Vec<String>> {
    if !gate.is_on() {
        return Err(vec![format!(
            "the pack index is off ({})",
            crate::ENABLE_KEY
        )]);
    }
    // Another version installed is updated in place (`weep_pack::install`:
    // the new one checked first; the caller keeps it on or off unless it
    // asks for more); the same version is not downloaded again.
    if installed_version(user_dir, &entry.id).is_some_and(|v| v == entry.version) {
        return Err(vec![format!(
            "the pack {} {} is installed already",
            entry.id, entry.version
        )]);
    }
    let bytes = download(entry, timeout).map_err(|e| vec![e])?;
    std::fs::create_dir_all(user_dir).map_err(|e| vec![format!("{}: {e}", user_dir.display())])?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    // Hidden, so the Plugins tab never lists it; a `.zip` by its name, as
    // `install` asks.
    let zip = user_dir.join(format!(
        ".download-{}-{}-{stamp}.zip",
        entry.id,
        std::process::id()
    ));
    std::fs::write(&zip, &bytes).map_err(|e| vec![format!("{}: {e}", zip.display())])?;
    let checked = |folder: &Path| {
        let mut c = check(folder);
        c.problems.extend(unlike_entry(folder, entry));
        c
    };
    let out = weep_pack::install::install_checked(&zip, user_dir, &checked);
    let _ = std::fs::remove_file(&zip);
    out
}
