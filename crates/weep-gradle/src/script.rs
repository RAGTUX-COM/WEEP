//! What Gradle's scripts say, read as text ([`crate::lex`]): a settings
//! script's projects, a build script's plugins, dependencies and
//! repositories. Nothing is evaluated: a project or a coordinate made by
//! code (a loop, a variable) is not seen.

use crate::lex::{self, Kind, Token};
use weep_maven::central::Repositories;
use weep_maven::pom::Word;

/// A settings script as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// `rootProject.name`.
    pub name: Option<String>,
    /// The projects `include` names, as Gradle's paths (`:app`, `:libs:a`),
    /// each parent of a nested one included too, in the order met.
    pub projects: Vec<String>,
    /// A project's folder set by `project(':x').projectDir = file('…')`.
    pub dirs: Vec<(String, String)>,
    /// `includeBuild`'s folders (other builds: not read).
    pub included_builds: Vec<String>,
}

/// A path as Gradle writes it: `a:b` and `:a:b` alike.
fn project_path(name: &str) -> String {
    let p = name.trim();
    if p.starts_with(':') {
        p.to_string()
    } else {
        format!(":{p}")
    }
}

/// The settings script's text read.
pub fn settings(text: &str) -> Settings {
    let t = lex::tokens(text);
    let mut out = Settings::default();
    let add = |out: &mut Settings, name: &str| {
        let path = project_path(name);
        let parts: Vec<&str> = path
            .trim_start_matches(':')
            .split(':')
            .filter(|p| !p.is_empty())
            .collect();
        for n in 1..=parts.len() {
            let p = format!(":{}", parts[..n].join(":"));
            if !out.projects.contains(&p) {
                out.projects.push(p);
            }
        }
    };
    let mut i = 0;
    while i < t.len() {
        let tok = &t[i];
        if tok.is_word("rootProject")
            && t.get(i + 1).is_some_and(|x| x.is_punct("."))
            && t.get(i + 2).is_some_and(|x| x.is_word("name"))
        {
            let mut j = i + 3;
            if t.get(j).is_some_and(|x| x.is_punct("=")) {
                j += 1;
            }
            if let Some(s) = t.get(j).filter(|x| x.is_plain_str()) {
                out.name = Some(s.text.clone());
            }
            i = j + 1;
            continue;
        }
        if tok.is_word("include") || tok.is_word("includeBuild") {
            let build = tok.is_word("includeBuild");
            let mut j = i + 1;
            let mut paren = 0;
            loop {
                match t.get(j) {
                    Some(x) if x.is_punct("(") => paren += 1,
                    Some(x) if x.is_punct(")") && paren > 0 => {
                        paren -= 1;
                        if paren == 0 {
                            j += 1;
                            break;
                        }
                    }
                    Some(x) if x.is_word("listOf") || x.is_word("arrayOf") => {}
                    Some(x) if x.kind == Kind::Str => {
                        if build {
                            out.included_builds.push(x.text.clone());
                        } else if x.is_plain_str() {
                            add(&mut out, &x.text);
                        }
                        // Groovy's `include 'a', 'b'` goes on after a comma.
                        if paren == 0 && !t.get(j + 1).is_some_and(|n| n.is_punct(",")) {
                            j += 1;
                            break;
                        }
                    }
                    Some(x) if x.is_punct(",") => {}
                    _ => break,
                }
                j += 1;
            }
            i = j.max(i + 1);
            continue;
        }
        // `project(':x').projectDir = file('path')` (or `new File(dir, 'path')`).
        if tok.is_word("project")
            && t.get(i + 1).is_some_and(|x| x.is_punct("("))
            && t.get(i + 2).is_some_and(|x| x.is_plain_str())
            && t.get(i + 3).is_some_and(|x| x.is_punct(")"))
            && t.get(i + 4).is_some_and(|x| x.is_punct("."))
            && t.get(i + 5).is_some_and(|x| x.is_word("projectDir"))
        {
            let end = (i + 14).min(t.len());
            if let Some(dir) = t[i + 6..end].iter().find(|x| x.is_plain_str()) {
                out.dirs
                    .push((project_path(&t[i + 2].text), dir.text.clone()));
            }
            i += 6;
            continue;
        }
        i += 1;
    }
    out
}

/// The plugins a build script applies, by their ids (`java`, `application`,
/// `org.jetbrains.kotlin.jvm`): its `plugins { }` block and `apply plugin:`
/// lines.
pub fn plugins(text: &str) -> Vec<String> {
    let t = lex::tokens(text);
    let mut out: Vec<String> = Vec::new();
    let mut push = |id: String| {
        if !out.contains(&id) {
            out.push(id);
        }
    };
    for block in lex::blocks(&t, "plugins") {
        let inner = &t[block];
        let mut i = 0;
        while i < inner.len() {
            let x = &inner[i];
            let next = inner.get(i + 1);
            if x.is_word("id") {
                // `id 'x'`, `id("x")`.
                let s = if next.is_some_and(|n| n.is_punct("(")) {
                    inner.get(i + 2)
                } else {
                    next
                };
                if let Some(s) = s.filter(|s| s.is_plain_str()) {
                    push(s.text.clone());
                }
            } else if x.is_word("kotlin") && next.is_some_and(|n| n.is_punct("(")) {
                if let Some(s) = inner.get(i + 2).filter(|s| s.is_plain_str()) {
                    push(format!("org.jetbrains.kotlin.{}", s.text));
                }
            } else if (x.kind == Kind::Str && x.quote == '`')
                || (x.kind == Kind::Word
                    && [
                        "java",
                        "application",
                        "groovy",
                        "war",
                        "base",
                        "scala",
                        "eclipse",
                        "idea",
                        "jacoco",
                        "checkstyle",
                        "pmd",
                        "signing",
                        "distribution",
                    ]
                    .contains(&x.text.as_str())
                    && (i == 0 || !inner[i - 1].is_punct("."))
                    && !next.is_some_and(|n| n.is_punct(".") || n.is_punct("(")))
            {
                push(x.text.clone());
            }
            i += 1;
        }
    }
    // `apply plugin: 'java'`, `apply(plugin = "java")`.
    for i in 0..t.len() {
        if t[i].is_word("plugin")
            && i > 0
            && (t[i - 1].is_word("apply") || t[i - 1].is_punct("("))
            && t.get(i + 1)
                .is_some_and(|n| n.is_punct(":") || n.is_punct("="))
        {
            if let Some(s) = t.get(i + 2).filter(|s| s.is_plain_str()) {
                push(s.text.clone());
            }
        }
    }
    out
}

/// A dependency a build script declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dependency {
    /// The configuration (`implementation`, `testImplementation`,
    /// `classpath`).
    pub configuration: String,
    pub group: String,
    pub artifact: String,
    /// The version as written, with its chars; `None` for none (a
    /// platform's, a constraint's).
    pub version: Option<Word>,
    /// The catalog alias it names instead (`libs.junit.jupiter` as
    /// `junit.jupiter`).
    pub alias: Option<String>,
}

/// `g:a[:v[:classifier]][@ext]` split, the version's chars from the
/// string's (`range` its contents').
fn notation(tok: &Token) -> Option<(String, String, Option<Word>)> {
    if !tok.is_plain_str() || tok.text.contains(char::is_whitespace) {
        return None;
    }
    let text = tok.text.split('@').next().unwrap_or("");
    let parts: Vec<&str> = text.split(':').collect();
    if !(2..=4).contains(&parts.len()) || parts[..2].iter().any(|p| p.is_empty()) {
        return None;
    }
    let version = parts.get(2).map(|v| {
        let start = tok.range.start + parts[0].chars().count() + parts[1].chars().count() + 2;
        Word {
            text: v.to_string(),
            range: start..start + v.chars().count(),
        }
    });
    Some((parts[0].to_string(), parts[1].to_string(), version))
}

/// The dependencies a build script's `dependencies { }` blocks declare
/// (`buildscript`'s too): string notations, Groovy's and Kotlin's map
/// notations (`group: 'g', name: 'a', version: 'v'`), catalog aliases.
pub fn dependencies(text: &str) -> Vec<Dependency> {
    let t = lex::tokens(text);
    let mut out: Vec<Dependency> = Vec::new();
    let mut seen_at: Vec<usize> = Vec::new();
    for block in lex::blocks(&t, "dependencies") {
        let inner = &t[block.clone()];
        let mut configuration = String::new();
        let mut i = 0;
        while i < inner.len() {
            let x = &inner[i];
            let at = block.start + i;
            // A statement's first word is its configuration.
            let starts = i == 0
                || inner[i - 1].line != x.line
                || inner[i - 1].is_punct(";")
                || inner[i - 1].is_punct("{")
                || inner[i - 1].is_punct("}");
            if x.kind == Kind::Word && starts {
                configuration = x.text.clone();
            }
            if seen_at.contains(&at) {
                i += 1;
                continue;
            }
            if let Some((group, artifact, version)) =
                (x.kind == Kind::Str).then(|| notation(x)).flatten()
            {
                seen_at.push(at);
                out.push(Dependency {
                    configuration: configuration.clone(),
                    group,
                    artifact,
                    version,
                    alias: None,
                });
            } else if x.is_word("group")
                && inner
                    .get(i + 1)
                    .is_some_and(|n| n.is_punct(":") || n.is_punct("="))
            {
                // A map notation: its three keys until the statement ends.
                let mut found = (None, None, None);
                let mut j = i;
                while j < inner.len()
                    && (j == i || inner[j].line == x.line || inner[j - 1].is_punct(","))
                {
                    let k = &inner[j];
                    let v = inner.get(j + 2).filter(|v| {
                        v.is_plain_str()
                            && inner[j + 1].text.len() == 1
                            && ":=".contains(&inner[j + 1].text)
                    });
                    if let Some(v) = v {
                        match k.text.as_str() {
                            "group" => found.0 = Some(v.text.clone()),
                            "name" => found.1 = Some(v.text.clone()),
                            "version" => {
                                found.2 = Some(Word {
                                    text: v.text.clone(),
                                    range: v.range.clone(),
                                })
                            }
                            _ => {}
                        }
                    }
                    j += 1;
                }
                if let (Some(group), Some(artifact)) = (found.0, found.1) {
                    out.push(Dependency {
                        configuration: configuration.clone(),
                        group,
                        artifact,
                        version: found.2,
                        alias: None,
                    });
                }
                i = j;
                continue;
            } else if x.is_word("libs") && inner.get(i + 1).is_some_and(|n| n.is_punct(".")) {
                let mut parts = Vec::new();
                let mut j = i + 1;
                while inner.get(j).is_some_and(|n| n.is_punct("."))
                    && inner.get(j + 1).is_some_and(|n| n.kind == Kind::Word)
                {
                    parts.push(inner[j + 1].text.clone());
                    j += 2;
                }
                let alias = parts.join(".");
                if !alias.is_empty()
                    && parts[0] != "plugins"
                    && parts[0] != "versions"
                    && parts[0] != "bundles"
                {
                    out.push(Dependency {
                        configuration: configuration.clone(),
                        group: String::new(),
                        artifact: String::new(),
                        version: None,
                        alias: Some(alias),
                    });
                }
                i = j;
                continue;
            }
            i += 1;
        }
    }
    out
}

/// The repositories a script's `repositories { }` blocks name, but those
/// of `pluginManagement { }` (where plugins, not dependencies, are
/// resolved), into `repos`.
pub fn repositories(text: &str, repos: &mut Repositories) {
    let t = lex::tokens(text);
    let skipped: Vec<std::ops::Range<usize>> = lex::blocks(&t, "pluginManagement");
    for block in lex::blocks(&t, "repositories") {
        if skipped.iter().any(|s| s.contains(&block.start)) {
            continue;
        }
        let inner = &t[block];
        let mut i = 0;
        while i < inner.len() {
            let x = &inner[i];
            let call = inner
                .get(i + 1)
                .is_some_and(|n| n.is_punct("(") || n.is_punct("{"));
            match x.text.as_str() {
                "mavenCentral" if call => {}
                "google" if call => repos.google = true,
                "mavenLocal" | "jcenter" | "gradlePluginPortal" | "ivy" | "flatDir"
                    if call && x.kind == Kind::Word =>
                {
                    repos.add_reason(format!("the build names the repository {}()", x.text));
                }
                "maven" if call && x.kind == Kind::Word => {
                    // Its URL: the first string inside its parentheses or braces.
                    let end = lex::closing(inner, i + 1).min(inner.len());
                    let url = inner[i + 1..end]
                        .iter()
                        .find(|s| s.kind == Kind::Str && s.text.contains("://"))
                        .map(|s| s.text.clone());
                    match url {
                        Some(url) => repos.add_url("", &url),
                        None => repos.add_reason("the build names a maven repository".into()),
                    }
                    i = end;
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_settings_script_names_its_projects() {
        let s = settings(
            "rootProject.name = 'shop'\ninclude 'app', ':libs:core'\ninclude(\"web\")\ninclude(\n  \"a\",\n  \"b\",\n)\nproject(':web').projectDir = file('frontend/web')\nincludeBuild('build-logic')\n// include 'commented'\n",
        );
        assert_eq!(s.name.as_deref(), Some("shop"));
        assert_eq!(
            s.projects,
            [":app", ":libs", ":libs:core", ":web", ":a", ":b"]
        );
        assert_eq!(s.dirs, [(":web".to_string(), "frontend/web".to_string())]);
        assert_eq!(s.included_builds, ["build-logic"]);
        let k = settings("rootProject.name = \"k\"\ninclude(\"app\", \"lib\")\n");
        assert_eq!(
            (k.name.as_deref(), k.projects.as_slice()),
            (Some("k"), &[":app".to_string(), ":lib".to_string()][..])
        );
    }

    #[test]
    fn a_build_scripts_plugins() {
        assert_eq!(
            plugins("plugins {\n  id 'java'\n  id(\"org.springframework.boot\") version \"3.2.0\"\n  kotlin(\"jvm\") version \"2.0.0\"\n  `java-library`\n  application\n  alias(libs.plugins.x)\n}\napply plugin: 'jacoco'\n"),
            ["java", "org.springframework.boot", "org.jetbrains.kotlin.jvm", "java-library", "application", "jacoco"]
        );
        assert_eq!(
            plugins("plugins { java }\njava { toolchain { } }"),
            ["java"]
        );
    }

    #[test]
    fn a_build_scripts_dependencies() {
        let text = "dependencies {\n  implementation 'com.google.guava:guava:33.0.0-jre'\n  testImplementation(\"org.junit.jupiter:junit-jupiter:5.10.2\")\n  testImplementation platform('org.junit:junit-bom:5.10.2')\n  runtimeOnly group: 'org.slf4j', name: 'slf4j-simple', version: '2.0.9'\n  implementation(libs.commons.lang3)\n  implementation \"x:y:$v\"\n  implementation project(':lib')\n  compileOnly 'org.projectlombok:lombok'\n}\nbuildscript { dependencies { classpath 'a.b:c:1' } }\n";
        let d = dependencies(text);
        let got: Vec<(String, String, Option<String>)> = d
            .iter()
            .map(|d| {
                (
                    d.configuration.clone(),
                    format!("{}:{}", d.group, d.artifact),
                    d.version.as_ref().map(|v| v.text.clone()),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (
                    "implementation".into(),
                    "com.google.guava:guava".into(),
                    Some("33.0.0-jre".into())
                ),
                (
                    "testImplementation".into(),
                    "org.junit.jupiter:junit-jupiter".into(),
                    Some("5.10.2".into())
                ),
                (
                    "testImplementation".into(),
                    "org.junit:junit-bom".into(),
                    Some("5.10.2".into())
                ),
                (
                    "runtimeOnly".into(),
                    "org.slf4j:slf4j-simple".into(),
                    Some("2.0.9".into())
                ),
                ("implementation".into(), ":".into(), None),
                (
                    "compileOnly".into(),
                    "org.projectlombok:lombok".into(),
                    None
                ),
                ("classpath".into(), "a.b:c".into(), Some("1".into())),
            ]
        );
        assert_eq!(d[4].alias.as_deref(), Some("commons.lang3"));
        let v = d[0].version.as_ref().unwrap();
        let chars: String = text
            .chars()
            .skip(v.range.start)
            .take(v.range.len())
            .collect();
        assert_eq!(chars, "33.0.0-jre");
        let k = dependencies("dependencies {\n    implementation(group = \"org.slf4j\", name = \"slf4j-api\", version = \"2.0.9\")\n}");
        assert_eq!(k[0].artifact, "slf4j-api");
        assert_eq!(k[0].version.as_ref().unwrap().text, "2.0.9");
    }

    #[test]
    fn repositories_but_central_and_googles_stop_the_lookups() {
        let mut r = Repositories::default();
        repositories("pluginManagement { repositories { gradlePluginPortal() } }\nrepositories { mavenCentral(); google() }", &mut r);
        assert!(r.google && r.elsewhere.is_none());
        let mut r = Repositories::default();
        repositories(
            "repositories { maven { url 'https://repo1.maven.org/maven2/' } }",
            &mut r,
        );
        assert!(r.elsewhere.is_none());
        let mut r = Repositories::default();
        repositories("repositories {\n  mavenCentral()\n  maven { url = uri(\"https://nexus.corp.example/m2\") }\n}", &mut r);
        assert_eq!(
            r.elsewhere.as_deref(),
            Some("the build names the repository https://nexus.corp.example/m2")
        );
        let mut r = Repositories::default();
        repositories("repositories { mavenLocal() }", &mut r);
        assert_eq!(
            r.elsewhere.as_deref(),
            Some("the build names the repository mavenLocal()")
        );
    }
}
