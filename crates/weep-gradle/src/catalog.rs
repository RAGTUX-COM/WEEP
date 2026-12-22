//! A Gradle version catalog (`gradle/libs.versions.toml`) read line by
//! line, tolerant of a half-typed file, each value with its chars: the
//! `[versions]` entries and the `[libraries]` coordinates. `[plugins]` are
//! Gradle's plugin portal's, not Maven Central's, and are not read.

use weep_maven::pom::Word;

/// A `[libraries]` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Library {
    /// Its alias as written (`junit-jupiter`).
    pub alias: String,
    pub group: String,
    pub artifact: String,
    /// Its own version (`version = "1.0"`, or the notation's third part).
    pub version: Option<Word>,
    /// The `[versions]` entry it names (`version.ref = "x"`), with the
    /// chars of the name.
    pub version_ref: Option<Word>,
}

/// The catalog as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalog {
    pub versions: Vec<(String, Word)>,
    pub libraries: Vec<Library>,
}

impl Catalog {
    pub fn version(&self, name: &str) -> Option<&Word> {
        self.versions
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, w)| w)
    }

    /// The library a build script names as `libs.<alias>` (`-`, `_` and
    /// `.` alike, as Gradle's accessors make them).
    pub fn library(&self, accessor: &str) -> Option<&Library> {
        let norm = |s: &str| s.replace(['-', '_'], ".").to_ascii_lowercase();
        let want = norm(accessor);
        self.libraries.iter().find(|l| norm(&l.alias) == want)
    }
}

/// The strings of a line with their chars (the line starting at `at`).
fn strings(line: &str, at: usize) -> Vec<(usize, Word)> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '#' {
            break;
        }
        if chars[i] == '"' || chars[i] == '\'' {
            let q = chars[i];
            let start = i + 1;
            let mut j = start;
            while j < chars.len() && chars[j] != q {
                j += 1;
            }
            out.push((
                i,
                Word {
                    text: chars[start..j].iter().collect(),
                    range: at + start..at + j,
                },
            ));
            i = j + 1;
            continue;
        }
        i += 1;
    }
    out
}

/// The value of `key = "…"` within a line (an inline table's key, or the
/// line's own), with its chars.
fn keyed(line: &str, at: usize, key: &str) -> Option<Word> {
    let chars: Vec<char> = line.chars().collect();
    let strs = strings(line, at);
    strs.into_iter().find_map(|(quote_at, word)| {
        let before: String = chars[..quote_at].iter().collect();
        let before = before.trim_end().strip_suffix('=')?.trim_end();
        let name_start = before
            .rfind(|c: char| !(c.is_alphanumeric() || c == '.' || c == '_' || c == '-'))
            .map_or(0, |p| p + 1);
        (before[name_start..].trim() == key).then_some(word)
    })
}

/// The catalog's text read.
pub fn parse(text: &str) -> Catalog {
    let mut out = Catalog::default();
    let mut section = String::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.chars().count();
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            section = trimmed
                .trim_matches(|c| c == '[' || c == ']')
                .trim()
                .to_string();
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().trim_matches('"').to_string();
        match section.as_str() {
            "versions" => {
                if value.trim_start().starts_with(['"', '\'']) {
                    if let Some((_, w)) = strings(line, start).into_iter().next() {
                        out.versions.push((key, w));
                    }
                }
            }
            "libraries" => {
                let v = value.trim_start();
                let lib = if v.starts_with(['"', '\'']) {
                    let Some((_, w)) = strings(line, start).into_iter().next() else {
                        continue;
                    };
                    let parts: Vec<&str> = w.text.split(':').collect();
                    if parts.len() < 2 {
                        continue;
                    }
                    let version = parts.get(2).map(|ver| {
                        let s =
                            w.range.start + parts[0].chars().count() + parts[1].chars().count() + 2;
                        Word {
                            text: ver.to_string(),
                            range: s..s + ver.chars().count(),
                        }
                    });
                    Library {
                        alias: key,
                        group: parts[0].into(),
                        artifact: parts[1].into(),
                        version,
                        version_ref: None,
                    }
                } else {
                    let (group, artifact) = match keyed(line, start, "module") {
                        Some(m) => match m.text.split_once(':') {
                            Some((g, a)) => (g.to_string(), a.to_string()),
                            None => continue,
                        },
                        None => match (keyed(line, start, "group"), keyed(line, start, "name")) {
                            (Some(g), Some(a)) => (g.text, a.text),
                            _ => continue,
                        },
                    };
                    Library {
                        alias: key,
                        group,
                        artifact,
                        version: keyed(line, start, "version"),
                        version_ref: keyed(line, start, "version.ref")
                            .or_else(|| keyed(line, start, "ref")),
                    }
                };
                out.libraries.push(lib);
            }
            _ => {}
        }
    }
    out
}

/// The file names a catalog has: Gradle's default one.
pub const FILE: &str = "libs.versions.toml";

#[cfg(test)]
mod tests {
    use super::*;

    const TOML: &str = "[versions]\njunit = \"5.10.2\"\nguava = { strictly = \"33.0.0-jre\" }\n\n[libraries]\njunit-jupiter = { module = \"org.junit.jupiter:junit-jupiter\", version.ref = \"junit\" }\ncommons-lang3 = { group = \"org.apache.commons\", name = \"commons-lang3\", version = \"3.12.0\" }\nslf4j = \"org.slf4j:slf4j-api:2.0.9\"\nbom = { module = \"org.junit:junit-bom\", version = { ref = \"junit\" } }\n\n[plugins]\nkotlin = { id = \"org.jetbrains.kotlin.jvm\", version = \"2.0.0\" }\n";

    fn chars(r: &std::ops::Range<usize>) -> String {
        TOML.chars().skip(r.start).take(r.len()).collect()
    }

    #[test]
    fn a_catalog_reads() {
        let c = parse(TOML);
        assert_eq!(c.versions.len(), 1);
        assert_eq!(chars(&c.version("junit").unwrap().range), "5.10.2");
        let names: Vec<String> = c
            .libraries
            .iter()
            .map(|l| format!("{}:{}", l.group, l.artifact))
            .collect();
        assert_eq!(
            names,
            [
                "org.junit.jupiter:junit-jupiter",
                "org.apache.commons:commons-lang3",
                "org.slf4j:slf4j-api",
                "org.junit:junit-bom"
            ]
        );
        let j = &c.libraries[0];
        assert_eq!(
            j.version_ref.as_ref().map(|w| chars(&w.range)),
            Some("junit".into())
        );
        assert!(j.version.is_none());
        assert_eq!(
            chars(&c.libraries[1].version.as_ref().unwrap().range),
            "3.12.0"
        );
        assert_eq!(
            chars(&c.libraries[2].version.as_ref().unwrap().range),
            "2.0.9"
        );
        assert_eq!(c.libraries[3].version_ref.as_ref().unwrap().text, "junit");
        assert_eq!(
            c.library("commons.lang3").unwrap().artifact,
            "commons-lang3"
        );
        assert_eq!(c.library("junit.jupiter").unwrap().alias, "junit-jupiter");
    }
}
