//! The Plugins tab's "Available" section as plain data (`docs/plugins.md`,
//! step 6): the pack index's entries as rows beside the installed packs,
//! each with what it asks for in the installed rows' words, what Install
//! would do (or why it cannot), and the section's own lines (the index off,
//! being read, failed, an old copy). `plugins_view.rs` draws them; the
//! fetch and the install are `weep-pack-index`'s.

use super::rows::{capability_words, Ask, PackRow};
use std::time::SystemTime;
use weep_pack_index::{Entry, Index, Origin};

/// Where the index is for the section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IndexState {
    /// `weep.packs.index.enable` is off: one line and a link to the
    /// setting, nothing fetched.
    Off,
    Loading,
    /// It could not be read and nothing is kept: why.
    Failed(String),
    /// Read: the rows show, with a line when it is an old copy.
    Ready {
        note: Option<String>,
    },
}

/// What Install does for a row, or why there is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Offer {
    Install,
    Installing,
    /// A pack of this id is installed (its version), this version.
    Installed(String),
    /// Another version of it is installed (that version): Update installs
    /// over it in place (`weep_pack::install`), keeping it on or off unless
    /// the new one asks for more.
    Update(String),
    /// A bundled pack has the id.
    Bundled,
    /// Its component's world is one this WEEP does not speak.
    Unspoken(String),
}

/// A row of the section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailableRow {
    pub entry: Entry,
    pub asks: Vec<Ask>,
    pub offer: Offer,
}

impl AvailableRow {
    pub fn id(&self) -> &str {
        &self.entry.id
    }
}

/// The index's entries as rows, against the installed rows (a user's pack
/// or a bundled one of the same id has no Install), the worlds this build's
/// host speaks and the ids being installed now.
pub fn available_rows(
    index: &Index,
    installed: &[PackRow],
    worlds: &[&str],
    installing: &[String],
) -> Vec<AvailableRow> {
    index
        .packs
        .iter()
        .map(|e| {
            let have = installed.iter().find(|r| r.id == e.id);
            let offer = if installing.contains(&e.id) {
                Offer::Installing
            } else if let Some(r) = have {
                if r.bundled {
                    Offer::Bundled
                } else if r.version.is_empty() || r.version == e.version {
                    Offer::Installed(r.version.clone())
                } else {
                    Offer::Update(r.version.clone())
                }
            } else if let Some(w) = e.world.as_ref().filter(|w| !worlds.contains(&w.as_str())) {
                Offer::Unspoken(w.clone())
            } else {
                Offer::Install
            };
            AvailableRow {
                asks: capability_words(&e.capabilities),
                entry: e.clone(),
                offer,
            }
        })
        .collect()
}

/// The rows a search leaves, by index: the text in the name, the id or the
/// description, case aside, as the installed rows' search.
pub fn filter(rows: &[AvailableRow], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    rows.iter()
        .enumerate()
        .filter(|(_, r)| {
            q.is_empty()
                || r.entry.name.to_lowercase().contains(&q)
                || r.entry.id.to_lowercase().contains(&q)
                || r.entry.description.to_lowercase().contains(&q)
        })
        .map(|(i, _)| i)
        .collect()
}

/// A size in the words a reader expects: bytes, KB, MB.
pub fn size_words(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} bytes")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", (bytes + 512) / 1024)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// The line under a row's name: its version and id, then its archive's size.
pub fn subtitle(row: &AvailableRow) -> String {
    let e = &row.entry;
    let head = if e.name == e.id {
        e.version.clone()
    } else {
        format!("{} · {}", e.version, e.id)
    };
    format!("{head} · {}", size_words(e.archive.size))
}

/// The row's right end: the button's label when it has one, else the words
/// in its place.
pub fn offer_words(offer: &Offer) -> (&'static str, bool) {
    match offer {
        Offer::Install => ("Install", true),
        Offer::Installing => ("Installing...", false),
        Offer::Installed(_) => ("Installed", false),
        Offer::Update(_) => ("Update", true),
        Offer::Bundled => ("Bundled", false),
        Offer::Unspoken(_) => ("Not for this WEEP", false),
    }
}

/// What the detail says under the buttons about the offer, if anything.
pub fn offer_note(row: &AvailableRow) -> Option<String> {
    let e = &row.entry;
    match &row.offer {
        Offer::Install => Some(
            "Install downloads it, checks its size and SHA-256 against the index, and leaves it off"
                .into(),
        ),
        Offer::Installing => Some(format!("Downloading {}", size_words(e.archive.size))),
        Offer::Installed(v) if *v == e.version => Some("Installed".into()),
        Offer::Installed(v) if v.is_empty() => {
            Some("A pack with this id is installed; remove it first to install this one".into())
        }
        Offer::Installed(v) => Some(format!(
            "Version {v} is installed; remove it first to install {}",
            e.version
        )),
        Offer::Update(v) => Some(format!(
            "Version {v} is installed. Update downloads {}, checks it, and puts it in its \
             place: on or off as it was, off if it asks for more",
            e.version
        )),
        Offer::Bundled => Some("A bundled pack has this id".into()),
        Offer::Unspoken(w) => Some(format!(
            "It needs {w}, which this WEEP does not speak{}",
            if crate::pack_host::worlds().is_empty() {
                " (built without the `plugins` feature)"
            } else {
                ""
            }
        )),
    }
}

/// The detail's facts: a title and its lines (no warning among them).
pub fn facts(e: &Entry) -> Vec<(&'static str, Vec<String>)> {
    vec![
        (
            "Code",
            vec![match &e.world {
                Some(w) => format!("A component on {w}, run in WEEP's sandbox"),
                None => "None: it is data only".to_string(),
            }],
        ),
        (
            "Archive",
            vec![
                format!("{} ({} bytes)", size_words(e.archive.size), e.archive.size),
                format!("SHA-256 {}", e.archive.sha256),
                e.archive.url.clone(),
            ],
        ),
        ("Licence", vec![e.license.clone()]),
        ("Source", vec![e.source.clone()]),
    ]
}

/// The section's line under its header when the rows are an old copy.
pub fn stale_note(origin: &Origin, fetched: SystemTime, now: SystemTime) -> Option<String> {
    let Origin::Stale(why) = origin else {
        return None;
    };
    let age = now.duration_since(fetched).map_or(0, |d| d.as_secs());
    let when = match age {
        0..=89 => "a minute ago".to_string(),
        90..=5399 => format!("{} minutes ago", (age + 30) / 60),
        5400..=129_599 => format!("{} hours ago", (age + 1800) / 3600),
        _ => format!("{} days ago", (age + 43_200) / 86_400),
    };
    Some(format!(
        "The copy read {when}; the index could not be read again: {why}"
    ))
}

/// The section's line with the index off, and its link's words.
pub const OFF_WORDS: &str = "The pack index on weep.cc is off.";
pub const OFF_LINK: &str = "Turn it on in Settings";
/// The settings group the link shows (`settings_schema.rs`).
pub const SETTINGS_GROUP: &str = "Pack Index";

#[cfg(test)]
mod tests {
    use super::*;

    fn index() -> Index {
        weep_pack_index::parse(
            r#"{"format": 1, "packs": [
              {"id": "sample", "name": "Sample", "version": "0.2.0", "description": "Words counted",
               "world": "weep:pack@0.2.0", "capabilities": {"readDocument": true},
               "archive": {"url": "https://weep.cc/packs/sample-0.2.0.zip", "size": 87935,
                           "sha256": "7b3d2d21a6aee72b468c9c208f52ffb544d2bfec5893d3619cc0d44f4684fa22"},
               "license": "MIT", "source": "https://example.org/s"},
              {"id": "zig", "name": "Zig", "version": "0.3.0", "description": "The Zig language",
               "capabilities": {"processes": ["zig", "sh"]},
               "archive": {"url": "https://example.org/zig.zip", "size": 900,
                           "sha256": "7b3d2d21a6aee72b468c9c208f52ffb544d2bfec5893d3619cc0d44f4684fa22"},
               "license": "MIT", "source": "https://example.org/z"},
              {"id": "toml", "name": "TOML", "version": "9.0.0", "description": "Another TOML",
               "world": "weep:pack@9.0.0", "capabilities": {},
               "archive": {"url": "https://example.org/t.zip", "size": 3000000,
                           "sha256": "7b3d2d21a6aee72b468c9c208f52ffb544d2bfec5893d3619cc0d44f4684fa22"},
               "license": "MIT", "source": "https://example.org/t"}
            ]}"#,
        )
        .unwrap()
    }

    fn installed(id: &str, version: &str, bundled: bool) -> PackRow {
        PackRow {
            id: id.into(),
            name: id.into(),
            version: version.into(),
            description: None,
            bundled,
            folder: None,
            on: false,
            loaded: false,
            gives: Vec::new(),
            asks: Vec::new(),
            problems: Vec::new(),
        }
    }

    #[test]
    fn each_row_says_what_install_would_do() {
        let worlds = ["weep:pack@0.1.0", "weep:pack@0.2.0"];
        let rows = available_rows(&index(), &[installed("toml", "0.1.0", true)], &worlds, &[]);
        let offers: Vec<&Offer> = rows.iter().map(|r| &r.offer).collect();
        assert_eq!(offers, [&Offer::Install, &Offer::Install, &Offer::Bundled]);
        assert_eq!(rows[0].asks[0].words, "Read the document it is asked about");
        assert!(rows[1].asks[0].warn, "sh may run any program");

        let rows = available_rows(
            &index(),
            &[installed("zig", "0.2.0", false)],
            &[],
            &["sample".to_string()],
        );
        assert_eq!(rows[0].offer, Offer::Installing);
        assert_eq!(rows[1].offer, Offer::Update("0.2.0".into()));
        assert_eq!(offer_words(&rows[1].offer), ("Update", true));
        assert!(offer_note(&rows[1])
            .unwrap()
            .starts_with("Version 0.2.0 is installed. Update downloads 0.3.0"));
        let same = available_rows(&index(), &[installed("zig", "0.3.0", false)], &[], &[]);
        assert_eq!(same[1].offer, Offer::Installed("0.3.0".into()));
        assert_eq!(rows[2].offer, Offer::Unspoken("weep:pack@9.0.0".into()));
        assert_eq!(offer_words(&rows[2].offer), ("Not for this WEEP", false));
        assert_eq!(offer_words(&Offer::Install), ("Install", true));
    }

    #[test]
    fn the_rows_lines_and_search() {
        let rows = available_rows(&index(), &[], &["weep:pack@0.2.0"], &[]);
        assert_eq!(subtitle(&rows[0]), "0.2.0 · sample · 86 KB");
        assert_eq!(subtitle(&rows[1]), "0.3.0 · zig · 900 bytes");
        assert_eq!(subtitle(&rows[2]), "9.0.0 · toml · 2.9 MB");
        assert_eq!(filter(&rows, ""), [0, 1, 2]);
        assert_eq!(filter(&rows, "ZIG"), [1]);
        assert_eq!(filter(&rows, "counted"), [0]);
        assert!(filter(&rows, "nothing").is_empty());
        let facts = facts(&rows[1].entry);
        assert_eq!(facts[0].1[0], "None: it is data only");
        assert_eq!(facts[1].1[0], "900 bytes (900 bytes)");
    }

    #[test]
    fn an_old_copy_says_so() {
        use std::time::Duration;
        let now = SystemTime::now();
        assert_eq!(stale_note(&Origin::Kept, now, now), None);
        let note = stale_note(
            &Origin::Stale("timed out".into()),
            now - Duration::from_secs(3 * 3600),
            now,
        )
        .unwrap();
        assert_eq!(
            note,
            "The copy read 3 hours ago; the index could not be read again: timed out"
        );
    }
}
