//! The index fetched and kept: one file in WEEP's cache folder
//! (`weep/pack-index/index.json` there, the app's `cache_dir`), holding
//! the address it came from, when, and the text as served. Within [`TTL`]
//! it answers without asking; after, or when the user asks again, the
//! address is asked and a good answer replaces it; a failure falls back on
//! the kept copy of the same address and says why. A copy of another
//! address (the user changed `weep.packs.index.url`) is never used.
//!
//! With the gate off nothing is asked and nothing is read: [`Failure::Off`].

use crate::{format, get, Gate, Index, MAX_INDEX, TTL};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The cache's file in `cache_dir`.
pub const CACHE_FILE: &str = "index.json";

/// Where an answer came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Asked now.
    Fetched,
    /// The kept copy, younger than [`TTL`]: nothing asked.
    Kept,
    /// The kept copy, because asking failed: why.
    Stale(String),
}

/// The index, where it came from and when it was fetched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub index: Index,
    pub origin: Origin,
    pub fetched: SystemTime,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// `weep.packs.index.enable` is off: nothing was asked or read.
    Off,
    /// Asking failed and nothing usable is kept: why.
    Fetch(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Off => write!(f, "the pack index is off ({})", crate::ENABLE_KEY),
            Failure::Fetch(why) => write!(f, "{why}"),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Kept {
    url: String,
    /// Seconds since the epoch.
    fetched: u64,
    text: String,
}

fn cache_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join(CACHE_FILE)
}

fn read_kept(cache_dir: &Path, url: &str) -> Option<(Index, SystemTime)> {
    let text = std::fs::read_to_string(cache_path(cache_dir)).ok()?;
    let kept: Kept = serde_json::from_str(&text).ok()?;
    if kept.url != url {
        return None;
    }
    let index = format::parse(&kept.text).ok()?;
    Some((index, UNIX_EPOCH + Duration::from_secs(kept.fetched)))
}

fn write_kept(cache_dir: &Path, url: &str, text: &str, at: SystemTime) {
    let kept = Kept {
        url: url.to_string(),
        fetched: at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        text: text.to_string(),
    };
    let Ok(json) = serde_json::to_string(&kept) else {
        return;
    };
    // Written beside, then moved: a reader never sees half a file.
    let path = cache_path(cache_dir);
    let part = cache_dir.join(format!(".{CACHE_FILE}.{}", std::process::id()));
    let done = std::fs::create_dir_all(cache_dir)
        .and_then(|()| std::fs::write(&part, json))
        .and_then(|()| std::fs::rename(&part, &path));
    if let Err(e) = done {
        let _ = std::fs::remove_file(&part);
        eprintln!("weep: the pack index's cache {}: {e}", path.display());
    }
}

/// The index for `gate`, from the kept copy in `cache_dir` while it is
/// younger than [`TTL`] (unless `again`: the user asked to look again),
/// else fetched with `timeout`. Blocking: call it off the main thread.
pub fn listing(
    gate: &Gate,
    cache_dir: &Path,
    again: bool,
    timeout: Duration,
) -> Result<Listing, Failure> {
    let Gate::On { url } = gate else {
        return Err(Failure::Off);
    };
    let kept = read_kept(cache_dir, url);
    let now = SystemTime::now();
    if let (false, Some((index, at))) = (again, &kept) {
        if now.duration_since(*at).is_ok_and(|age| age < TTL) {
            return Ok(Listing {
                index: index.clone(),
                origin: Origin::Kept,
                fetched: *at,
            });
        }
    }
    let fetched = get(url, timeout, MAX_INDEX).and_then(|bytes| {
        let text = String::from_utf8(bytes).map_err(|_| "the index is not UTF-8".to_string())?;
        let index = format::parse(&text)?;
        Ok((text, index))
    });
    match (fetched, kept) {
        (Ok((text, index)), _) => {
            write_kept(cache_dir, url, &text, now);
            Ok(Listing {
                index,
                origin: Origin::Fetched,
                fetched: now,
            })
        }
        (Err(why), Some((index, at))) => Ok(Listing {
            index,
            origin: Origin::Stale(why),
            fetched: at,
        }),
        (Err(why), None) => Err(Failure::Fetch(why)),
    }
}
