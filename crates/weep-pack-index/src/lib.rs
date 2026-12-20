//! The pack index (`docs/plugins.md`, step 6): a file on weep.cc listing
//! packs, each with its version, what it asks for, and its archive's
//! address, size and SHA-256. No gpui.
//!
//! - **The gate** ([`Gate`]): nothing is fetched, and the cache is not
//!   read, unless `weep.packs.index.enable` is true in the user's own
//!   settings (`USER_ONLY`, as `weep.packs.enabled`: the caller hands
//!   [`Gate::from_user`] `Settings::load`'s, never one with a workspace's
//!   keys over it). The address is [`DEFAULT_URL`] unless the user's own
//!   `weep.packs.index.url` names another (a mirror, a test's server).
//! - **The index** ([`format`]): format 1, the schema in weep-site's
//!   `sites/weep/packs/index.schema.json`; an index that breaks it is
//!   refused whole, with the reason.
//! - **Fetched** ([`fetch`]): one GET with WEEP's user agent and a time
//!   limit, kept in WEEP's cache folder, used again within [`TTL`] without
//!   asking; a failed fetch falls back on the kept copy and says why.
//! - **Installed** ([`archive`]): on the user's click only; the archive is
//!   downloaded, its size and SHA-256 checked against the entry before
//!   anything is unpacked, then it goes through `weep_pack::install`'s path,
//!   and is refused unless its `pack.toml` is the entry's (id, version,
//!   world, capabilities). A pack already installed is refused: updating in
//!   place is a seam ([`archive::install`]). Nothing is ever updated unasked.
//!
//! No account, no telemetry: the requests carry `weep/<version>` and nothing
//! else.

pub mod archive;
pub mod fetch;
pub mod format;

pub use archive::{download, install, verify};
pub use fetch::{listing, Failure, Listing, Origin};
pub use format::{parse, Archive, Entry, Index};

use std::time::Duration;

/// Where the index is unless the user's own settings say otherwise.
pub const DEFAULT_URL: &str = "https://weep.cc/packs/index.json";
/// The format this WEEP reads; another is refused, saying which.
pub const FORMAT: u64 = 1;
/// The settings keys, both read from the user's own settings alone.
pub const ENABLE_KEY: &str = "weep.packs.index.enable";
pub const URL_KEY: &str = "weep.packs.index.url";
/// What every request says it is: no user, host or contact detail.
pub const USER_AGENT: &str = concat!("weep/", env!("CARGO_PKG_VERSION"));
/// The time limit of the index's fetch, from connecting to the last byte
/// (estimate: the file is a few kilobytes).
pub const INDEX_TIMEOUT: Duration = Duration::from_secs(10);
/// The time limit of an archive's download (estimate: as js-debug's).
pub const ARCHIVE_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a fetched index is used without asking again (estimate).
pub const TTL: Duration = Duration::from_secs(60 * 60);
/// The largest index read.
pub const MAX_INDEX: u64 = 4 << 20;
/// The largest archive an entry may pin (the schema's maximum).
pub const MAX_ARCHIVE: u64 = 64 << 20;

/// Whether the index may be fetched, and from where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    /// `weep.packs.index.enable` is not true: nothing is fetched or read.
    Off,
    On {
        url: String,
    },
}

impl Gate {
    /// From the user's own settings (WEEP's file over Fleet's), never one
    /// with a workspace's keys laid over it.
    pub fn from_user(user: &weep_settings::Settings) -> Gate {
        if !user.weep_packs_index_enable() {
            return Gate::Off;
        }
        Gate::On {
            url: user
                .weep_packs_index_url()
                .unwrap_or_else(|| DEFAULT_URL.to_string()),
        }
    }

    pub fn is_on(&self) -> bool {
        matches!(self, Gate::On { .. })
    }
}

/// Whether `url` may be asked: HTTPS, or plain HTTP to this machine alone
/// (`127.0.0.1`, `localhost`, `[::1]`: a test's server, a local mirror).
/// The index's own address and every archive's are held to it.
pub fn usable_url(url: &str) -> Result<(), String> {
    let rest = if let Some(rest) = url.strip_prefix("https://") {
        rest
    } else if let Some(rest) = url.strip_prefix("http://") {
        let host = host_of(rest);
        if !matches!(host, "127.0.0.1" | "localhost" | "[::1]") {
            return Err(format!("{url} is not HTTPS"));
        }
        rest
    } else {
        return Err(format!("{url} is not an HTTPS address"));
    };
    if host_of(rest).is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("{url} is not an address"));
    }
    Ok(())
}

/// The host of what follows `scheme://`, without the port.
fn host_of(rest: &str) -> &str {
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    if authority.starts_with('[') {
        return authority
            .find(']')
            .map_or(authority, |end| &authority[..=end]);
    }
    authority.split(':').next().unwrap_or("")
}

/// One agent for a request: WEEP's user agent, the time limit, HTTPS only
/// unless the address is a local one.
pub(crate) fn agent(url: &str, timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .user_agent(USER_AGENT)
        .https_only(url.starts_with("https://"))
        .build()
        .into()
}

/// GETs `url` and reads at most `limit` bytes of its body; more is an
/// error. Blocking: call it off the main thread.
pub(crate) fn get(url: &str, timeout: Duration, limit: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    usable_url(url)?;
    let mut response = agent(url, timeout)
        .get(url)
        .call()
        .map_err(|e| format!("{url}: {e}"))?;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{url}: {e}"))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{url}: more than {limit} bytes"));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_is_off_unless_the_user_turned_it_on() {
        let none = weep_settings::Settings::parse("{}").unwrap();
        assert_eq!(Gate::from_user(&none), Gate::Off);
        let url_only =
            weep_settings::Settings::parse(r#"{"weep.packs.index.url": "https://x.org/i.json"}"#)
                .unwrap();
        assert_eq!(Gate::from_user(&url_only), Gate::Off);
        let on = weep_settings::Settings::parse(r#"{"weep.packs.index.enable": true}"#).unwrap();
        assert_eq!(
            Gate::from_user(&on),
            Gate::On {
                url: DEFAULT_URL.into()
            }
        );
        let mirror = weep_settings::Settings::parse(
            r#"{"weep.packs.index.enable": true, "weep.packs.index.url": " https://m.org/i.json "}"#,
        )
        .unwrap();
        assert_eq!(
            Gate::from_user(&mirror),
            Gate::On {
                url: "https://m.org/i.json".into()
            }
        );
    }

    #[test]
    fn a_workspace_cannot_turn_it_on() {
        let user = weep_settings::Settings::parse("{}").unwrap();
        let layer: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
            r#"{"weep.packs.index.enable": true, "weep.packs.index.url": "http://127.0.0.1:1/i.json"}"#,
        )
        .unwrap();
        // The workspace's keys are laid over the user's for that workspace's
        // other settings; the gate is made from the user's alone.
        let merged = user.with_workspace(&layer);
        assert!(merged.weep_packs_index_enable(), "the layer does say it");
        assert_eq!(Gate::from_user(&user), Gate::Off);
        let dir = tempfile::tempdir().unwrap();
        let got = listing(&Gate::from_user(&user), dir.path(), false, INDEX_TIMEOUT);
        assert_eq!(got.unwrap_err(), Failure::Off);
    }

    #[test]
    fn only_https_or_this_machine() {
        for good in [
            "https://weep.cc/packs/index.json",
            "http://127.0.0.1:8080/i.json",
            "http://localhost/i.json",
            "http://[::1]:9/x",
        ] {
            assert_eq!(usable_url(good), Ok(()), "{good}");
        }
        for bad in [
            "http://weep.cc/packs/index.json",
            "http://127.0.0.1.evil.org/i.json",
            "http://localhost@evil.org/x",
            "ftp://weep.cc/x",
            "file:///etc/passwd",
            "https://",
            "https://a b/x",
            "weep.cc/x",
        ] {
            assert!(usable_url(bad).is_err(), "{bad}");
        }
    }
}
