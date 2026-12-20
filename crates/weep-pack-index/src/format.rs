//! The index's format 1, as weep-site's `index.schema.json` has it:
//!
//! ```json
//! { "format": 1, "packs": [ { "id": "sample", "name": "Sample", "version": "0.2.0",
//!   "description": "...", "world": "weep:pack@0.2.0", "capabilities": { "readDocument": true },
//!   "archive": { "url": "https://weep.cc/packs/sample-0.2.0.zip", "size": 87935,
//!                "sha256": "7b3d..." },
//!   "license": "MIT", "source": "https://github.com/..." } ] }
//! ```
//!
//! [`parse`] holds an index to the schema's rules and refuses it whole
//! when one entry breaks them, naming the entry and the rule. Two things
//! it does differently: a key the format does not know is passed over (a
//! key added to format 1 leaves this WEEP working; a change it would
//! misread is a new `format`, refused), except in `capabilities`, where an
//! unknown key refuses the index (WEEP cannot show what it does not know a
//! pack asks for); and an archive may be at a plain HTTP address on this
//! machine ([`crate::usable_url`]), for tests and local mirrors.

use crate::{usable_url, FORMAT, MAX_ARCHIVE};
use serde::Deserialize;
use weep_pack::{valid_id, Capabilities};

/// The index: its packs, in its order (the ids', as the site writes it).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    pub packs: Vec<Entry>,
}

impl Index {
    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.packs.iter().find(|e| e.id == id)
    }
}

/// One pack the index lists.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// The world its component is written against; `None` for data only.
    #[serde(default)]
    pub world: Option<String>,
    /// Its `pack.toml`'s `[capabilities]`, which the archive's must equal.
    pub capabilities: Capabilities,
    pub archive: Archive,
    pub license: String,
    pub source: String,
}

/// Where an entry's `.zip` is, and its pin.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Archive {
    pub url: String,
    pub size: u64,
    /// Lowercase hex.
    pub sha256: String,
}

/// The index in `text`, or why it is refused.
pub fn parse(text: &str) -> Result<Index, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("the index is not JSON: {e}"))?;
    match value.get("format").and_then(serde_json::Value::as_u64) {
        Some(FORMAT) => {}
        Some(n) => {
            return Err(format!(
                "the index is in format {n}; this WEEP reads format {FORMAT} (a newer WEEP may read it)"
            ))
        }
        None => return Err("the index has no format number".into()),
    }
    // Each entry on its own, so a refusal names it.
    let Some(items) = value.get("packs").and_then(serde_json::Value::as_array) else {
        return Err("the index has no list of packs".into());
    };
    let mut packs: Vec<Entry> = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let label = || {
            item.get("id")
                .and_then(serde_json::Value::as_str)
                .map_or_else(
                    || format!("entry {}", i + 1),
                    |id| format!("entry {} ({id})", i + 1),
                )
        };
        let entry: Entry = serde_json::from_value(item.clone())
            .map_err(|e| format!("the index's {}: {e}", label()))?;
        entry_problem(&entry)
            .map_or(Ok(()), |why| Err(format!("the index's {}: {why}", label())))?;
        if packs.iter().any(|p| p.id.eq_ignore_ascii_case(&entry.id)) {
            return Err(format!("the index lists {} twice", entry.id));
        }
        packs.push(entry);
    }
    Ok(Index { packs })
}

/// What breaks the schema's rules in an entry that deserialized.
fn entry_problem(e: &Entry) -> Option<String> {
    let one_line = |s: &str| !s.chars().any(char::is_control);
    if !valid_id(&e.id) {
        return Some(format!(
            "the id {:?} is not ASCII letters, digits and `-`",
            e.id
        ));
    }
    if e.name.trim().is_empty() || e.name.chars().count() > 64 || !one_line(&e.name) {
        return Some("its name is not one line of 1 to 64 characters".into());
    }
    if !is_version(&e.version) {
        return Some(format!(
            "its version {:?} is not major.minor.patch",
            e.version
        ));
    }
    if e.description.trim().is_empty() || e.description.chars().count() > 300 {
        return Some("its description is not 1 to 300 characters".into());
    }
    if let Some(world) = &e.world {
        if !world.strip_prefix("weep:pack@").is_some_and(is_version) {
            return Some(format!("its world {world:?} is not weep:pack@<version>"));
        }
    }
    if let Err(why) = e.capabilities.check() {
        return Some(why);
    }
    let a = &e.archive;
    if let Err(why) = usable_url(&a.url) {
        return Some(format!("its archive: {why}"));
    }
    if !a.url.to_ascii_lowercase().ends_with(".zip") || a.url.len() > 2048 {
        return Some("its archive's address does not name a .zip".into());
    }
    if a.size == 0 || a.size > MAX_ARCHIVE {
        return Some(format!(
            "its archive's size {} is not 1 byte to {} MB",
            a.size,
            MAX_ARCHIVE >> 20
        ));
    }
    if a.sha256.len() != 64
        || !a
            .sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Some("its archive's SHA-256 is not 64 lowercase hex digits".into());
    }
    if e.license.trim().is_empty() || e.license.len() > 64 || !one_line(&e.license) {
        return Some("its licence is not an SPDX expression".into());
    }
    if !e.source.starts_with("https://") || e.source.len() > 2048 || !one_line(&e.source) {
        return Some("its source is not an HTTPS address".into());
    }
    None
}

fn is_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The sample pack's entry as weep-site writes it.
    pub const SAMPLE: &str = r#"{
      "format": 1,
      "packs": [
        {
          "id": "sample",
          "name": "Sample",
          "version": "0.2.0",
          "description": "WEEP's sample pack",
          "world": "weep:pack@0.2.0",
          "capabilities": { "readDocument": true },
          "archive": {
            "url": "https://weep.cc/packs/sample-0.2.0.zip",
            "size": 87935,
            "sha256": "7b3d2d21a6aee72b468c9c208f52ffb544d2bfec5893d3619cc0d44f4684fa22"
          },
          "license": "MIT",
          "source": "https://github.com/RAGTUX-COM/WEEP/tree/main/examples/pack"
        }
      ]
    }"#;

    fn with(change: impl FnOnce(&mut serde_json::Value)) -> Result<Index, String> {
        let mut v: serde_json::Value = serde_json::from_str(SAMPLE).unwrap();
        change(&mut v);
        parse(&v.to_string())
    }

    #[test]
    fn the_sites_index_reads() {
        let index = parse(SAMPLE).unwrap();
        let e = index.get("sample").unwrap();
        assert_eq!(e.version, "0.2.0");
        assert!(e.capabilities.read_document);
        assert_eq!(e.archive.size, 87935);
        assert_eq!(
            parse(r#"{"format": 1, "packs": []}"#).unwrap(),
            Index::default()
        );
    }

    #[test]
    fn a_key_added_is_passed_over_but_not_in_capabilities() {
        assert!(with(|v| v["packs"][0]["homepage"] = "https://x.org".into()).is_ok());
        assert!(with(|v| v["generated"] = "today".into()).is_ok());
        let why = with(|v| v["packs"][0]["capabilities"]["clipboard"] = true.into()).unwrap_err();
        assert!(
            why.contains("entry 1 (sample)") && why.contains("clipboard"),
            "{why}"
        );
        let why = with(|v| v["packs"][0]["capabilities"]["network"] = true.into()).unwrap_err();
        assert!(why.contains("network"), "{why}");
    }

    type Change = Box<dyn FnOnce(&mut serde_json::Value)>;

    #[test]
    fn each_rule_refuses_the_index() {
        let cases: Vec<(Change, &str)> = vec![
            (Box::new(|v| v["format"] = 2.into()), "format 2"),
            (Box::new(|v| v["format"] = "1".into()), "no format"),
            (Box::new(|v| v["packs"] = 1.into()), "no list"),
            (Box::new(|v| v["packs"][0]["id"] = "a b".into()), "the id"),
            (
                Box::new(|v| v["packs"][0]["version"] = "1.0".into()),
                "major.minor",
            ),
            (Box::new(|v| v["packs"][0]["name"] = "".into()), "name"),
            (
                Box::new(|v| v["packs"][0]["world"] = "other@1.0.0".into()),
                "world",
            ),
            (
                Box::new(|v| v["packs"][0]["archive"]["sha256"] = "ABC".into()),
                "SHA-256",
            ),
            (
                Box::new(|v| v["packs"][0]["archive"]["size"] = 0.into()),
                "size",
            ),
            (
                Box::new(|v| v["packs"][0]["archive"]["size"] = (MAX_ARCHIVE + 1).into()),
                "size",
            ),
            (
                Box::new(|v| v["packs"][0]["archive"]["url"] = "http://weep.cc/x.zip".into()),
                "HTTPS",
            ),
            (
                Box::new(|v| v["packs"][0]["archive"]["url"] = "https://weep.cc/x.tar".into()),
                ".zip",
            ),
            (
                Box::new(|v| v["packs"][0]["source"] = "git@x:y".into()),
                "source",
            ),
            (
                Box::new(|v| v["packs"][0]["capabilities"]["processes"] = "sh".into()),
                "sequence",
            ),
            (
                Box::new(|v| {
                    v["packs"][0]["capabilities"]["processes"] = serde_json::json!(["rm -rf"])
                }),
                "command line",
            ),
            (
                Box::new(|v| {
                    v["packs"][0].as_object_mut().unwrap().remove("license");
                }),
                "license",
            ),
            (
                Box::new(|v| {
                    let e = v["packs"][0].clone();
                    v["packs"].as_array_mut().unwrap().push(e);
                }),
                "twice",
            ),
        ];
        for (change, words) in cases {
            let why = with(change).unwrap_err();
            assert!(why.contains(words), "{words}: {why}");
        }
        assert!(parse("<html>").unwrap_err().contains("not JSON"));
    }
}
