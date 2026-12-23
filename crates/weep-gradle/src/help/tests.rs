use super::*;
use std::time::Duration;
use weep_maven::central::{Artifact, Config};

/// A client whose cache already holds what Central said, and which can
/// ask nothing (its address is closed): every answer is the cache's.
fn seeded(cache: &Path, artifacts: &[(&str, &str, &[&str])]) -> Central {
    let dir = cache.join("artifacts");
    std::fs::create_dir_all(&dir).unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    for (g, a, versions) in artifacts {
        let body = serde_json::to_string(&Artifact {
            group: g.to_string(),
            artifact: a.to_string(),
            versions: versions.iter().map(|v| v.to_string()).collect(),
            release: versions.last().map(|v| v.to_string()),
        })
        .unwrap();
        std::fs::write(
            dir.join(format!("{g}!!{a}.json")),
            format!("{{\"fetched\":{now},\"found\":true}}\n{body}"),
        )
        .unwrap();
    }
    Central::new(Config {
        url: "http://127.0.0.1:9".into(),
        cache_dir: cache.to_path_buf(),
        ttl: Duration::from_secs(3600),
        timeout: Duration::from_secs(1),
    })
}

const ARTIFACTS: &[(&str, &str, &[&str])] = &[
    ("junit", "junit", &["4.12", "4.13.1", "4.13.2"]),
    ("org.apache.commons", "commons-lang3", &["3.12.0", "3.14.0"]),
    (
        "com.google.guava",
        "guava",
        &["32.1.3-jre", "33.0.0-android", "33.0.0-jre"],
    ),
];

fn chars(text: &str, r: &Range<usize>) -> String {
    text.chars().skip(r.start).take(r.len()).collect()
}

fn at(text: &str, mark: &str) -> usize {
    text.chars().count()
        - text[text.find(mark).unwrap() + mark.len()..]
            .chars()
            .count()
}

const SCRIPT: &str = "plugins { id 'java' }\nrepositories { mavenCentral() }\ndependencies {\n  testImplementation 'junit:junit:4.12'\n  implementation(\"com.google.guava:guava:32.1.3-jre\")\n  runtimeOnly group: 'org.apache.commons', name: 'commons-lang3', version: '3.12.0'\n  implementation \"x.y:z:$v\"\n}\n";

#[test]
fn a_build_script_gets_hints_and_fixes() {
    let cache = tempfile::tempdir().unwrap();
    let help = GradleHelp::new(seeded(cache.path(), ARTIFACTS));
    let s = help.survey(SCRIPT, None, Network::Off);
    let hints: Vec<&str> = s.hints.iter().map(|h| h.label.as_str()).collect();
    assert_eq!(
        hints,
        ["latest: 4.13.2", "latest: 33.0.0-jre", "latest: 3.14.0"]
    );
    let f = &s.findings[0];
    assert_eq!(chars(SCRIPT, &f.range), "4.12");
    let (title, edit) = f.fix.clone().unwrap();
    assert_eq!(
        (
            title.as_str(),
            chars(SCRIPT, &edit.range).as_str(),
            edit.text.as_str()
        ),
        ("Update version to 4.13.2", "4.12", "4.13.2")
    );
    assert_eq!(chars(SCRIPT, &s.findings[2].range), "3.12.0");
    // Another repository named: nothing looked up, why said with lookups on.
    let corp = SCRIPT.replace(
        "mavenCentral()",
        "maven { url 'https://nexus.corp.example/m2' }",
    );
    let s = help.survey(&corp, None, Network::On);
    assert!(s.findings.is_empty());
    assert_eq!(
        s.hints[0].label,
        "not looked up: the build names the repository https://nexus.corp.example/m2"
    );
}

#[test]
fn a_catalog_gets_hints_where_a_library_names_its_version() {
    let cache = tempfile::tempdir().unwrap();
    let help = GradleHelp::new(seeded(cache.path(), ARTIFACTS));
    let toml = "[versions]\nlang3 = \"3.12.0\"\n\n[libraries]\ncommons-lang3 = { module = \"org.apache.commons:commons-lang3\", version.ref = \"lang3\" }\njunit = \"junit:junit:4.13.2\"\n";
    let s = help.survey(toml, None, Network::Off);
    assert_eq!(s.findings.len(), 1);
    let f = &s.findings[0];
    assert_eq!(chars(toml, &f.range), "lang3");
    assert_eq!(chars(toml, &f.fix.as_ref().unwrap().1.range), "3.12.0");
    // Completion in the entry a library names, and in a notation.
    let caret = at(toml, "lang3 = \"3.1");
    let items: Vec<String> = help
        .complete(toml, caret, Network::Off, false)
        .items
        .into_iter()
        .map(|i| i.label)
        .collect();
    assert_eq!(items, ["3.14.0", "3.12.0"]);
    let caret = at(toml, "junit:junit:4.13");
    let ctx = context(toml, caret).unwrap();
    assert_eq!(
        (
            ctx.artifact.as_str(),
            ctx.typed.as_str(),
            chars(toml, &ctx.replace).as_str()
        ),
        ("junit", "4.13", "4.13.2")
    );
}

#[test]
fn versions_complete_in_a_scripts_notations() {
    let cache = tempfile::tempdir().unwrap();
    let help = GradleHelp::new(seeded(cache.path(), ARTIFACTS));
    let caret = at(SCRIPT, "junit:junit:4.1");
    assert!(help.plan(SCRIPT, caret).is_some());
    let items: Vec<String> = help
        .complete(SCRIPT, caret, Network::Off, false)
        .items
        .into_iter()
        .map(|i| i.label)
        .collect();
    assert_eq!(items, ["4.13.2", "4.13.1", "4.12"]);
    // Guava's `-android` and `-jre` are releases both.
    let caret = at(SCRIPT, "guava:guava:");
    let items: Vec<String> = help
        .complete(SCRIPT, caret, Network::Off, false)
        .items
        .into_iter()
        .map(|i| i.label)
        .collect();
    assert_eq!(items, ["33.0.0-jre", "33.0.0-android", "32.1.3-jre"]);
    let caret = at(SCRIPT, "version: '3.");
    let ctx = context(SCRIPT, caret).unwrap();
    assert_eq!(
        (
            ctx.group.as_str(),
            ctx.artifact.as_str(),
            ctx.typed.as_str()
        ),
        ("org.apache.commons", "commons-lang3", "3.")
    );
    assert!(context(SCRIPT, at(SCRIPT, "id 'ja")).is_none());
    assert!(context(SCRIPT, at(SCRIPT, "'junit:jun")).is_none());
}
