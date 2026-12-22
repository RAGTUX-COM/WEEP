//! A `pom.xml` as read (`crate::xml`): what the tree and the help need,
//! each value with its chars. Nothing is inherited or interpolated but a
//! `${property}` of the file's own `<properties>` where asked
//! ([`Pom::property`]); Maven's effective model is Maven's.

use crate::xml::{self, Element};
use std::ops::Range;

/// A value with the chars of its text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    pub range: Range<usize>,
}

impl Word {
    fn of(e: &Element) -> Word {
        Word {
            text: e.text.clone(),
            range: e.text_range.clone(),
        }
    }
}

/// Where a coordinate stands in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Dependency,
    /// Under `<dependencyManagement>`.
    Managed,
    Plugin,
    /// Under `<pluginManagement>`.
    ManagedPlugin,
    /// A plugin's own `<dependencies>`.
    PluginDependency,
    /// An extension (`<build><extensions>`).
    Extension,
    Parent,
}

/// A dependency, a plugin, an extension or the parent: its coordinates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coordinate {
    pub group: Option<Word>,
    pub artifact: Word,
    pub version: Option<Word>,
    pub scope: Option<String>,
    pub place: Place,
    /// The profile it is in.
    pub profile: Option<String>,
    /// The chars of the whole element.
    pub range: Range<usize>,
    /// A plugin's goals as its executions name them.
    pub goals: Vec<String>,
}

impl Coordinate {
    /// `group:artifact`, a plugin's group defaulted to Maven's
    /// (`org.apache.maven.plugins`).
    pub fn key(&self) -> Option<String> {
        let group = match (&self.group, self.place) {
            (Some(g), _) => g.text.clone(),
            (None, Place::Plugin | Place::ManagedPlugin) => "org.apache.maven.plugins".into(),
            (None, _) => return None,
        };
        Some(format!("{group}:{}", self.artifact.text))
    }

    /// A plugin's prefix (`maven-compiler-plugin` → `compiler`,
    /// `exec-maven-plugin` → `exec`), as Maven makes one by its naming
    /// rule; `None` where the name follows neither form.
    pub fn prefix(&self) -> Option<String> {
        let a = self.artifact.text.as_str();
        a.strip_prefix("maven-")
            .and_then(|r| r.strip_suffix("-plugin"))
            .or_else(|| a.strip_suffix("-maven-plugin"))
            .filter(|p| !p.is_empty())
            .map(str::to_string)
    }
}

/// A `<repository>` (or plugin repository, or mirror): its id and URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub id: String,
    pub url: String,
}

/// A `<profile>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub active_by_default: bool,
    pub modules: Vec<String>,
}

/// The file as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pom {
    pub group: Option<Word>,
    pub artifact: Option<Word>,
    pub version: Option<Word>,
    pub packaging: Option<String>,
    pub name: Option<String>,
    pub parent: Option<Coordinate>,
    /// The parent's `<relativePath>` (`../pom.xml` when absent; empty: none
    /// in the folders).
    pub parent_path: Option<String>,
    pub modules: Vec<String>,
    pub properties: Vec<(String, Word)>,
    /// Dependencies, managed ones, plugins, managed plugins, plugins'
    /// dependencies, extensions; the parent last (it is also [`Pom::parent`]).
    pub coordinates: Vec<Coordinate>,
    pub repositories: Vec<Repository>,
    pub profiles: Vec<Profile>,
}

/// Maven's lifecycle phases a tree shows: the default lifecycle's main
/// ones with `clean` and `site` before and after, IDEA's Maven tool's
/// list (IDEA 2026.3's help pages; the probe did not reach it).
pub const PHASES: &[&str] = &[
    "clean", "validate", "compile", "test", "package", "verify", "install", "site", "deploy",
];

fn coordinate(e: &Element, place: Place, profile: Option<&str>) -> Option<Coordinate> {
    let artifact = e.child("artifactId").map(Word::of)?;
    let goals = e
        .at("executions")
        .into_iter()
        .flat_map(|x| x.children_named("execution"))
        .flat_map(|x| {
            x.at("goals")
                .into_iter()
                .flat_map(|g| g.children_named("goal"))
        })
        .map(|g| g.text.clone())
        .filter(|g| !g.is_empty())
        .fold(Vec::<String>::new(), |mut all, g| {
            if !all.contains(&g) {
                all.push(g);
            }
            all
        });
    Some(Coordinate {
        group: e.child("groupId").map(Word::of),
        artifact,
        version: e.child("version").map(Word::of),
        scope: e.child_text("scope").map(str::to_string),
        place,
        profile: profile.map(str::to_string),
        range: e.range.clone(),
        goals,
    })
}

/// The coordinates, repositories and modules under a `<project>` or a
/// `<profile>` (the same elements stand under both).
fn body(pom: &mut Pom, e: &Element, profile: Option<&str>) {
    let mut add = |list: Option<&Element>, child: &str, place: Place| {
        for d in list.into_iter().flat_map(|l| l.children_named(child)) {
            if let Some(c) = coordinate(d, place, profile) {
                pom.coordinates.push(c);
                if matches!(place, Place::Plugin | Place::ManagedPlugin) {
                    for pd in d
                        .at("dependencies")
                        .into_iter()
                        .flat_map(|l| l.children_named("dependency"))
                    {
                        if let Some(c) = coordinate(pd, Place::PluginDependency, profile) {
                            pom.coordinates.push(c);
                        }
                    }
                }
            }
        }
    };
    add(e.child("dependencies"), "dependency", Place::Dependency);
    add(
        e.at("dependencyManagement/dependencies"),
        "dependency",
        Place::Managed,
    );
    add(e.at("build/plugins"), "plugin", Place::Plugin);
    add(
        e.at("build/pluginManagement/plugins"),
        "plugin",
        Place::ManagedPlugin,
    );
    add(e.at("build/extensions"), "extension", Place::Extension);
    for list in ["repositories", "pluginRepositories"] {
        for r in e.child(list).into_iter().flat_map(|l| l.children.iter()) {
            pom.repositories.push(Repository {
                id: r.child_text("id").unwrap_or("").to_string(),
                url: r.child_text("url").unwrap_or("").to_string(),
            });
        }
    }
}

impl Pom {
    /// The file's text read.
    pub fn parse(text: &str) -> Pom {
        let Some(root) = xml::root(text).filter(|r| r.name == "project") else {
            return Pom::default();
        };
        let mut pom = Pom {
            group: root.child("groupId").map(Word::of),
            artifact: root.child("artifactId").map(Word::of),
            version: root.child("version").map(Word::of),
            packaging: root.child_text("packaging").map(str::to_string),
            name: root.child_text("name").map(str::to_string),
            ..Pom::default()
        };
        pom.modules = modules(&root);
        pom.properties = root
            .child("properties")
            .into_iter()
            .flat_map(|p| p.children.iter())
            .map(|p| (p.name.clone(), Word::of(p)))
            .collect();
        body(&mut pom, &root, None);
        for p in root
            .child("profiles")
            .into_iter()
            .flat_map(|l| l.children_named("profile"))
        {
            let id = p.child_text("id").unwrap_or("").to_string();
            body(&mut pom, p, Some(&id));
            pom.profiles.push(Profile {
                active_by_default: p
                    .at("activation/activeByDefault")
                    .is_some_and(|a| a.text == "true"),
                modules: modules(p),
                id,
            });
        }
        if let Some(parent) = root.child("parent") {
            pom.parent_path = parent.child("relativePath").map(|r| r.text.clone());
            pom.parent = coordinate(parent, Place::Parent, None);
            pom.coordinates.extend(pom.parent.clone());
        }
        pom
    }

    /// Its groupId, else its parent's.
    pub fn group_id(&self) -> Option<&str> {
        self.group
            .as_ref()
            .or(self.parent.as_ref().and_then(|p| p.group.as_ref()))
            .map(|w| w.text.as_str())
    }

    /// Its version, else its parent's.
    pub fn version_text(&self) -> Option<&str> {
        self.version
            .as_ref()
            .or(self.parent.as_ref().and_then(|p| p.version.as_ref()))
            .map(|w| w.text.as_str())
    }

    pub fn artifact_id(&self) -> &str {
        self.artifact.as_ref().map_or("", |w| w.text.as_str())
    }

    /// The file's own property `name`, where it has one.
    pub fn property(&self, name: &str) -> Option<&Word> {
        self.properties
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, w)| w)
    }

    /// The property a value names whole (`${junit.version}`).
    pub fn reference(value: &str) -> Option<&str> {
        value
            .strip_prefix("${")
            .and_then(|r| r.strip_suffix('}'))
            .filter(|n| !n.is_empty() && !n.contains(['$', '{', '}']))
    }
}

fn modules(e: &Element) -> Vec<String> {
    e.child("modules")
        .into_iter()
        .flat_map(|m| m.children_named("module"))
        .map(|m| m.text.clone())
        .filter(|m| !m.is_empty())
        .collect()
}

/// Maven's `settings.xml`: whether it sends requests anywhere but Maven
/// Central (a mirror, a repository of a profile), in words.
pub fn settings_elsewhere(text: &str) -> Option<String> {
    let root = xml::root(text)?;
    if let Some(m) = root.at("mirrors").and_then(|m| m.child("mirror")) {
        let id = m.child_text("id").unwrap_or("a mirror");
        return Some(format!("settings.xml names the mirror {id}"));
    }
    let repo = root
        .at("profiles")
        .into_iter()
        .flat_map(|p| p.children_named("profile"))
        .flat_map(|p| {
            ["repositories", "pluginRepositories"]
                .into_iter()
                .filter_map(|l| p.child(l))
                .flat_map(|l| l.children.iter())
        })
        .find(|r| !crate::central::is_central_url(r.child_text("url").unwrap_or("")))?;
    Some(format!(
        "settings.xml names the repository {}",
        repo.child_text("id").unwrap_or("of a profile")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const POM: &str = r#"<project>
  <parent><groupId>org.springframework.boot</groupId><artifactId>spring-boot-starter-parent</artifactId><version>3.2.0</version><relativePath/></parent>
  <artifactId>app</artifactId>
  <packaging>jar</packaging>
  <properties><junit.version>4.13.1</junit.version></properties>
  <modules><module>core</module><module>web</module></modules>
  <dependencies>
    <dependency><groupId>junit</groupId><artifactId>junit</artifactId><version>${junit.version}</version><scope>test</scope></dependency>
  </dependencies>
  <build><plugins><plugin><artifactId>maven-surefire-plugin</artifactId><version>3.2.5</version>
    <executions><execution><goals><goal>test</goal></goals></execution></executions>
  </plugin><plugin><groupId>org.codehaus.mojo</groupId><artifactId>exec-maven-plugin</artifactId></plugin></plugins></build>
  <profiles><profile><id>it</id><activation><activeByDefault>true</activeByDefault></activation><modules><module>it</module></modules>
    <repositories><repository><id>corp</id><url>https://repo.example.com/m2</url></repository></repositories>
  </profile></profiles>
</project>"#;

    #[test]
    fn the_pom_reads() {
        let pom = Pom::parse(POM);
        assert_eq!(pom.artifact_id(), "app");
        assert_eq!(pom.group_id(), Some("org.springframework.boot"));
        assert_eq!(pom.version_text(), Some("3.2.0"));
        assert_eq!(pom.parent_path.as_deref(), Some(""));
        assert_eq!(pom.modules, ["core", "web"]);
        assert_eq!(pom.profiles[0].id, "it");
        assert!(pom.profiles[0].active_by_default);
        assert_eq!(pom.profiles[0].modules, ["it"]);
        let junit = &pom.coordinates[0];
        assert_eq!(junit.key().as_deref(), Some("junit:junit"));
        let v = junit.version.as_ref().unwrap();
        assert_eq!(Pom::reference(&v.text), Some("junit.version"));
        assert_eq!(pom.property("junit.version").unwrap().text, "4.13.1");
        let surefire = &pom.coordinates[1];
        assert_eq!(surefire.place, Place::Plugin);
        assert_eq!(
            surefire.key().as_deref(),
            Some("org.apache.maven.plugins:maven-surefire-plugin")
        );
        assert_eq!(surefire.prefix().as_deref(), Some("surefire"));
        assert_eq!(surefire.goals, ["test"]);
        assert_eq!(pom.coordinates[2].prefix().as_deref(), Some("exec"));
        assert_eq!(
            pom.repositories,
            [Repository {
                id: "corp".into(),
                url: "https://repo.example.com/m2".into()
            }]
        );
        assert_eq!(pom.coordinates.last().unwrap().place, Place::Parent);
        assert!(Pom::parse("not xml").artifact.is_none());
    }

    #[test]
    fn settings_that_send_elsewhere() {
        assert_eq!(
            settings_elsewhere("<settings><mirrors><mirror><id>corp</id><mirrorOf>*</mirrorOf></mirror></mirrors></settings>").as_deref(),
            Some("settings.xml names the mirror corp")
        );
        assert!(
            settings_elsewhere("<settings><localRepository>/x</localRepository></settings>")
                .is_none()
        );
        let central = "<settings><profiles><profile><repositories><repository><id>c</id><url>https://repo1.maven.org/maven2/</url></repository></repositories></profile></profiles></settings>";
        assert!(settings_elsewhere(central).is_none());
    }
}
