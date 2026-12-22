use super::*;
use crate::central::tests::{config, Server};

const POM: &str = r#"<project>
  <modelVersion>4.0.0</modelVersion>
  <groupId>demo</groupId><artifactId>app</artifactId><version>1.0</version>
  <properties>
    <jupiter.version>5.9.0</jupiter.version>
  </properties>
  <dependencies>
    <dependency><groupId>junit</groupId><artifactId>junit</artifactId><version>4.12</version></dependency>
    <dependency><groupId>org.junit.jupiter</groupId><artifactId>junit-jupiter</artifactId><version>${jupiter.version}</version></dependency>
    <dependency><groupId>junit</groupId><artifactId>gone</artifactId><version>1.0</version></dependency>
    <dependency><groupId>demo</groupId><artifactId>core</artifactId><version>1.0-SNAPSHOT</version></dependency>
  </dependencies>
  <build><plugins><plugin><artifactId>maven-surefire-plugin</artifactId><version>3.2.5</version></plugin></plugins></build>
</project>"#;

fn chars(text: &str, r: &Range<usize>) -> String {
    text.chars().skip(r.start).take(r.len()).collect()
}

fn serve(server: &Server) {
    server.artifact("junit", "junit", &["4.12", "4.13.1", "4.13.2"]);
    server.artifact(
        "org.junit.jupiter",
        "junit-jupiter",
        &["5.9.0", "5.10.0-M1", "5.10.2"],
    );
    server.artifact(
        "org.apache.maven.plugins",
        "maven-surefire-plugin",
        &["3.2.5"],
    );
}

#[test]
fn a_pom_gets_hints_findings_and_fixes() {
    let server = Server::start();
    serve(&server);
    let cache = tempfile::tempdir().unwrap();
    let help = PomHelp::with_central(Central::new(config(&server.url, cache.path())));
    // Off with nothing cached: nothing asked, nothing said.
    let off = help.survey(POM, None, Network::Off);
    assert!(off.hints.is_empty() && off.findings.is_empty());
    assert_eq!(server.count(), 0);
    let s = help.survey(POM, None, Network::On);
    let hints: Vec<&str> = s.hints.iter().map(|h| h.label.as_str()).collect();
    assert_eq!(
        hints,
        [
            "latest: 4.13.2",
            "latest: 5.10.2",
            "not looked up: a SNAPSHOT"
        ]
    );
    let junit = &s.findings[0];
    assert_eq!(chars(POM, &junit.range), "4.12");
    assert_eq!(
        junit.message,
        "A newer version of `junit:junit` is available: 4.13.2"
    );
    let (title, edit) = junit.fix.clone().unwrap();
    assert_eq!(
        (title.as_str(), edit.text.as_str()),
        ("Update version to 4.13.2", "4.13.2")
    );
    // A property's version: found where it is named, fixed where it is.
    let jupiter = &s.findings[1];
    assert_eq!(chars(POM, &jupiter.range), "${jupiter.version}");
    assert_eq!(chars(POM, &jupiter.fix.as_ref().unwrap().1.range), "5.9.0");
    assert_eq!(
        s.findings[2].message,
        "No artifact `junit:gone` on Maven Central"
    );
    assert_eq!(s.findings.len(), 3, "{:?}", s.findings);
    // The SNAPSHOT was not asked; the cache answers with the network off.
    let asked = server.requests.lock().unwrap().len();
    assert_eq!(asked, 4);
    assert_eq!(help.survey(POM, None, Network::Off).findings.len(), 3);
}

#[test]
fn a_pom_naming_another_repository_asks_nothing() {
    let server = Server::start();
    serve(&server);
    let cache = tempfile::tempdir().unwrap();
    let help = PomHelp::with_central(Central::new(config(&server.url, cache.path())));
    let text = POM.replace(
        "<dependencies>",
        "<repositories><repository><id>corp</id><url>https://nexus.corp.example/m2</url></repository></repositories>\n  <dependencies>",
    );
    let s = help.survey(&text, None, Network::On);
    assert!(s.findings.is_empty());
    assert!(s.hints.iter().all(|h| h.label
        == "not looked up: the build names the repository corp"
        || h.label == "not looked up: a SNAPSHOT"));
    assert_eq!(server.count(), 0);
    // So does a parent in the workspace that names one.
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir_all(root.join("app")).unwrap();
    std::fs::write(
        root.join("pom.xml"),
        "<project><artifactId>parent</artifactId><repositories><repository><id>corp</id><url>https://nexus.corp.example/m2</url></repository></repositories></project>",
    )
    .unwrap();
    let child = POM.replace("<groupId>demo</groupId><artifactId>app</artifactId>", "<parent><groupId>demo</groupId><artifactId>parent</artifactId><version>1</version></parent><artifactId>app</artifactId>");
    let s = help.survey_at(&root.join("app/pom.xml"), &root, &child, None, Network::On);
    assert!(s.findings.is_empty(), "{:?}", s.findings);
    assert_eq!(server.count(), 0);
}

#[test]
fn versions_complete_in_a_version_and_a_property() {
    let server = Server::start();
    serve(&server);
    let cache = tempfile::tempdir().unwrap();
    let help = PomHelp::with_central(Central::new(config(&server.url, cache.path())));
    let at = |text: &str, mark: &str| {
        text.chars().count()
            - text[text.find(mark).unwrap() + mark.len()..]
                .chars()
                .count()
    };
    let caret = at(POM, "<artifactId>junit</artifactId><version>4.1");
    let ctx = context(POM, caret).unwrap();
    assert_eq!(
        (
            ctx.group.as_str(),
            ctx.artifact.as_str(),
            ctx.typed.as_str()
        ),
        ("junit", "junit", "4.1")
    );
    assert_eq!(chars(POM, &ctx.replace), "4.12");
    assert!(help.plan(POM, caret).is_some());
    let items: Vec<String> = help
        .complete(POM, caret, Network::On, false)
        .items
        .into_iter()
        .map(|i| i.label)
        .collect();
    assert_eq!(items, ["4.13.2", "4.13.1", "4.12"]);
    // In the property a version names.
    let caret = at(POM, "<jupiter.version>5.");
    let c = help.complete(POM, caret, Network::On, false);
    let items: Vec<(String, Option<String>)> =
        c.items.into_iter().map(|i| (i.label, i.detail)).collect();
    assert_eq!(
        items,
        [
            ("5.10.2".to_string(), Some("latest".to_string())),
            ("5.9.0".to_string(), None)
        ]
    );
    // A plugin's group is Maven's own when it names none.
    let caret = at(
        POM,
        "<artifactId>maven-surefire-plugin</artifactId><version>",
    );
    assert_eq!(
        context(POM, caret).unwrap().group,
        "org.apache.maven.plugins"
    );
    // Elsewhere: nothing.
    assert!(context(POM, at(POM, "<groupId>jun")).is_none());
    assert!(help.plan(POM, 3).is_none());
    // An empty version: the caret right after its start tag.
    let empty = "<project><dependencies><dependency><groupId>junit</groupId><artifactId>junit</artifactId><version></version></dependency></dependencies></project>";
    let caret = at(empty, "<version>");
    let ctx = context(empty, caret).unwrap();
    assert_eq!(
        (ctx.typed.as_str(), ctx.replace.clone()),
        ("", caret..caret)
    );
}
