use super::*;
use serde_json::json;
use std::process::Command;

/// The command line a row resolves to: Fleet's type, through `weep_run`.
fn line(row: &Value) -> (String, Vec<String>) {
    let config: weep_run::RunConfig = serde_json::from_value(row.clone()).unwrap();
    let cwd = std::path::PathBuf::from(row["workingDir"].as_str().unwrap());
    let command = config.command(&cwd, None).unwrap();
    (spawned(command.program), command.args)
}

/// A bare program as a spawn names it: Windows starts a bare name only as
/// an `.exe`, and Maven's is `mvn.cmd` (the app's runs name it so through
/// `weep_toolchain::Resolved::spawned`). Elsewhere as it is.
fn spawned(program: String) -> String {
    if cfg!(windows) && !program.contains(['/', '\\']) {
        if let Some(found) = crate::program::on_path(&program) {
            return found.display().to_string();
        }
    }
    program
}

/// A temporary folder as the tools name it: links resolved (macOS's
/// temporary folder sits behind one), without the `\\?\` Windows resolves
/// to, which a JVM refuses (`Bad pathname`) and Maven never prints.
fn real(dir: &Path) -> PathBuf {
    let path = std::fs::canonicalize(dir).unwrap();
    match path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => PathBuf::from(plain),
        None => path,
    }
}
fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

const ROOT: &str = r#"<project>
  <modelVersion>4.0.0</modelVersion>
  <groupId>demo</groupId><artifactId>shop</artifactId><version>1.0</version><packaging>pom</packaging>
  <modules><module>core</module><module>app</module><module>gone</module></modules>
  <profiles>
    <profile><id>it</id><modules><module>it</module></modules></profile>
    <profile><id>fast</id><activation><activeByDefault>true</activeByDefault></activation></profile>
  </profiles>
</project>"#;

const CORE: &str = r#"<project>
  <parent><groupId>demo</groupId><artifactId>shop</artifactId><version>1.0</version></parent>
  <artifactId>core</artifactId>
  <dependencies><dependency><groupId>junit</groupId><artifactId>junit</artifactId><version>4.13.2</version><scope>test</scope></dependency></dependencies>
  <build><plugins>
    <plugin><groupId>org.codehaus.mojo</groupId><artifactId>exec-maven-plugin</artifactId><version>3.1.0</version>
      <executions><execution><goals><goal>java</goal></goals></execution></executions></plugin>
    <plugin><groupId>com.example.tools</groupId><artifactId>odd</artifactId><version>2</version>
      <executions><execution><goals><goal>check</goal></goals></execution></executions></plugin>
  </plugins></build>
</project>"#;

fn fixture() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    write(&root, "pom.xml", ROOT);
    write(&root, "core/pom.xml", CORE);
    write(
        &root,
        "app/pom.xml",
        "<project><parent><groupId>demo</groupId><artifactId>shop</artifactId><version>1.0</version></parent><artifactId>app</artifactId></project>",
    );
    write(
        &root,
        "it/pom.xml",
        "<project><parent><groupId>demo</groupId><artifactId>shop</artifactId><version>1.0</version></parent><artifactId>it</artifactId></project>",
    );
    (dir, root)
}

fn labels(nodes: &[Node]) -> Vec<String> {
    nodes.iter().map(|n| n.label.clone()).collect()
}

#[test]
fn a_reactor_reads_as_its_modules_phases_plugins_and_profiles() {
    let (_dir, root) = fixture();
    // Read from a module's folder, the reactor's root answers.
    let project = load(&root.join("core")).unwrap();
    assert_eq!(project.root(), root.as_path());
    assert!(project.covers(&root.join("core/pom.xml")));
    assert!(project.covers(&root.join("it/pom.xml")));
    assert!(!project.covers(&root.join("other/pom.xml")));
    let choices = project.choices(&|_| None, None);
    let tree = project.tree(&choices);
    let shop = &tree[0];
    assert_eq!(
        (shop.label.as_str(), shop.note.as_str()),
        ("shop", "demo:1.0 · pom")
    );
    assert_eq!(
        shop.actions
            .iter()
            .map(|a| a.label.as_str())
            .collect::<Vec<_>>(),
        ["Reload project", "Download dependencies"]
    );
    assert_eq!(labels(&shop.children), ["Lifecycle", "Modules", "Profiles"]);
    assert_eq!(labels(&shop.children[0].children), PHASES);
    // The profile `it`'s module shows once `it` is chosen.
    assert_eq!(labels(&shop.children[1].children), ["core", "app"]);
    let core = &shop.children[1].children[0];
    assert_eq!(
        labels(&core.children),
        ["Lifecycle", "Plugins", "Dependencies"]
    );
    let plugins = &core.children[1].children;
    assert_eq!(labels(plugins), ["exec", "com.example.tools:odd:2"]);
    assert_eq!(labels(&plugins[0].children), ["exec:java"]);
    assert_eq!(core.children[2].children[0].note, "4.13.2 · test");
    let profiles = &shop.children[2].children;
    assert_eq!(labels(profiles), ["it", "fast"]);
    assert_eq!(profiles[0].check.map(|c| c.on), Some(false));
    assert_eq!(profiles[1].check.map(|c| c.on), Some(true));
    assert_eq!(
        project.notes(&choices),
        ["The module gone holds no pom.xml"]
    );

    // Choosing `it` and leaving `fast` out: `-P it,!fast`, and `it` shows.
    let mut choices = choices;
    project.toggle(&mut choices, "profile:it").unwrap();
    project.toggle(&mut choices, "profile:fast").unwrap();
    assert!(project.toggle(&mut choices, "phase:.:compile").is_err());
    let tree = project.tree(&choices);
    assert_eq!(labels(&tree[0].children[1].children), ["core", "app", "it"]);
    let row = project
        .launch(&choices, "phase:core:compile", "run")
        .unwrap()
        .row;
    // Fleet's `maven` row (the join): the phase in `tasks`, the options
    // in `args`.
    assert_eq!(row["type"], "maven");
    assert_eq!(row["tasks"], json!(["compile"]));
    assert_eq!(row["args"], json!(["-P", "it,!fast", "-pl", "core"]));
    assert!(row.get("program").is_none());
    assert_eq!(line(&row).1, ["compile", "-P", "it,!fast", "-pl", "core"]);
    assert_eq!(row["workingDir"], root.display().to_string());
    assert_eq!(row["name"], "mvn compile (core)");
    let row = project
        .launch(
            &choices,
            "goal:core:org.codehaus.mojo:exec-maven-plugin:java",
            "run",
        )
        .unwrap()
        .row;
    assert_eq!(row["tasks"], json!(["exec:java"]));
    let row = project
        .launch(&choices, "goal:core:com.example.tools:odd:check", "run")
        .unwrap()
        .row;
    assert_eq!(row["tasks"], json!(["com.example.tools:odd:2:check"]));
    let reload = project.launch(&choices, "module:.", "reload").unwrap().row;
    assert_eq!(reload["tasks"], json!(["validate"]));
    assert_eq!(reload["args"], json!(["-P", "it,!fast"]));
    let download = project
        .launch(&choices, "module:.", "download")
        .unwrap()
        .row;
    assert_eq!(download["tasks"], json!(["dependency:go-offline"]));
    assert!(project.reads_again_after("module:.", "download"));
    assert!(!project.reads_again_after("phase:.:compile", "run"));
    // The choice survives a read again; a profile that went does not.
    let mut kept = choices.clone();
    kept["profiles"]["gone"] = json!(true);
    project.retain(&mut kept);
    assert!(kept["profiles"].get("gone").is_none());
    let again = project.choices(&|_| None, Some(&choices));
    assert_eq!(again["profiles"], choices["profiles"]);
}

#[test]
fn fleets_keys_name_the_program_and_the_user_settings() {
    let (_dir, root) = fixture();
    let project = load(&root).unwrap();
    let home = root.join("maven-home");
    // Maven's launcher by the system's name (`bin\mvn.cmd` on Windows).
    let mvn = home
        .join("bin")
        .join(if cfg!(windows) { "mvn.cmd" } else { "mvn" });
    std::fs::create_dir_all(mvn.parent().unwrap()).unwrap();
    std::fs::write(&mvn, "").unwrap();
    let setting = |key: &str| match key {
        "maven.home" => Some(json!([home.display().to_string()])),
        "maven.user.settings" => Some(json!("/etc/maven/corp.xml")),
        _ => None,
    };
    let choices = project.choices(&setting, None);
    let row = project
        .launch(&choices, "phase:.:package", "run")
        .unwrap()
        .row;
    assert_eq!(
        program(&root, choices["home"].as_str()).program,
        mvn.display().to_string()
    );
    // No profile differs from its default here: no `-P`.
    assert_eq!(row["args"], json!(["-s", "/etc/maven/corp.xml"]));
    // The row's own line takes the same Maven once the app has told the
    // workspace's settings (`weep_run::jvm::program::set_maven`), and the
    // settings file once.
    crate::program::set_maven(
        &root,
        crate::program::MavenSettings {
            home: Some(home.display().to_string()),
            user_settings: Some("/etc/maven/corp.xml".into()),
        },
    );
    let (program, args) = line(&row);
    assert_eq!(program, mvn.display().to_string());
    assert_eq!(args, ["package", "-s", "/etc/maven/corp.xml"]);
    crate::program::set_maven(&root, Default::default());
}

#[test]
fn the_wrapper_is_the_program_once_its_maven_is_downloaded() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "pom.xml",
        "<project><artifactId>w</artifactId></project>",
    );
    write(root, "mvnw", "#!/bin/sh\n");
    write(root, "mvnw.cmd", "");
    let url = "https://repo.maven.apache.org/maven2/org/apache/maven/apache-maven/3.9.9/apache-maven-3.9.9-bin.zip";
    write(
        root,
        ".mvn/wrapper/maven-wrapper.properties",
        &format!("distributionUrl={url}\n"),
    );
    let m2 = root.join("m2");
    assert!(wrapper_installed(url, &m2).is_none());
    write(&m2, "wrapper/dists/apache-maven-3.9.9/d5b1/bin/mvn", "");
    assert_eq!(
        wrapper_installed(url, &m2),
        Some(m2.join("wrapper/dists/apache-maven-3.9.9/d5b1/bin/mvn"))
    );
    // An older wrapper's layout.
    let m2b = root.join("m2b");
    write(
        &m2b,
        "wrapper/dists/apache-maven-3.9.9-bin/x1/apache-maven-3.9.9/bin/mvn",
        "",
    );
    assert!(wrapper_installed(url, &m2b).is_some());
    let corp = "https://nexus.corp.example/repository/maven/org/apache/maven/apache-maven/3.9.9/apache-maven-3.9.9-bin.zip";
    let words = |url: &str| {
        let project = MavenProject {
            root: root.to_path_buf(),
            modules: vec![Module {
                dir: root.to_path_buf(),
                rel: ".".into(),
                pom: Pom::parse("<project><artifactId>w</artifactId></project>"),
                modules: Vec::new(),
                profile: None,
            }],
            missing: Vec::new(),
            choose: program,
        };
        write(
            root,
            ".mvn/wrapper/maven-wrapper.properties",
            &format!("distributionUrl={url}\n"),
        );
        let p = program(root, None);
        (p.how.clone(), project.notes(&Value::Null))
    };
    // With no `mvn` on PATH (the test's PATH may have one: then `mvn`).
    if crate::program::on_path("mvn").is_none() {
        let (how, notes) = words(url);
        assert!(matches!(how, How::WrapperDownloads(_)));
        assert_eq!(
            notes,
            ["mvnw downloads Maven from repo.maven.apache.org on the first click"]
        );
        let (_, notes) = words(corp);
        assert_eq!(notes, ["mvnw downloads Maven from nexus.corp.example (not Maven Central) on the first click"]);
    }
}

/// Decision 39, Maven's half: with a wrapper whose Maven is not
/// downloaded, the reactor's row says the machine's Maven that runs in its
/// place (`PATH`'s, or Fleet's `maven.home`) and offers "Download the
/// wrapper's Maven", which runs `mvnw --version` once and reads the
/// projects again; with the wrapper's Maven there, neither.
#[test]
fn a_wrapper_not_downloaded_is_said_and_its_download_offered() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "pom.xml",
        "<project><groupId>g</groupId><artifactId>demo</artifactId><version>1</version></project>",
    );
    let script = root.join(if cfg!(windows) { "mvnw.cmd" } else { "mvnw" });
    write(
        root,
        script.file_name().unwrap().to_str().unwrap(),
        "#!/bin/sh\n",
    );
    write(
        root,
        ".mvn/wrapper/maven-wrapper.properties",
        "distributionUrl=https://repo.maven.apache.org/maven2/org/apache/maven/apache-maven/3.9.9/apache-maven-3.9.9-bin.zip\n",
    );
    fn on_path(_: &Path, _: Option<&str>) -> Program {
        Program {
            program: "mvn".into(),
            how: How::Path,
        }
    }
    fn at_home(_: &Path, _: Option<&str>) -> Program {
        Program {
            program: "/opt/maven/bin/mvn".into(),
            how: How::Home,
        }
    }
    fn downloaded(root: &Path, _: Option<&str>) -> Program {
        Program {
            program: root.join("mvnw").display().to_string(),
            how: How::Wrapper,
        }
    }
    let offered = |p: &dyn Project| {
        p.tree(&Value::Null)[0]
            .actions
            .iter()
            .map(|a| (a.id.to_string(), a.label.clone()))
            .collect::<Vec<_>>()
    };
    let download = (
        DOWNLOAD_WRAPPER.to_string(),
        "Download the wrapper's Maven".to_string(),
    );
    let p = load_choosing(root, on_path).unwrap();
    assert_eq!(
        p.notes(&Value::Null),
        ["mvn from PATH; this project's wrapper asks for Maven 3.9.9, not yet downloaded"]
    );
    assert!(offered(p.as_ref()).contains(&download));
    let launch = p
        .launch(&Value::Null, "module:.", DOWNLOAD_WRAPPER)
        .unwrap();
    assert_eq!(launch.row["type"], "command");
    assert_eq!(launch.row["name"], "Download the wrapper's Maven (demo)");
    assert_eq!(
        launch.row["args"].as_array().unwrap().last().unwrap(),
        "--version"
    );
    assert!(p.reads_again_after("module:.", DOWNLOAD_WRAPPER));
    let p = load_choosing(root, at_home).unwrap();
    assert_eq!(
        p.notes(&Value::Null),
        ["mvn from maven.home (/opt/maven/bin/mvn); this project's wrapper asks for Maven 3.9.9, not yet downloaded"]
    );
    let p = load_choosing(root, downloaded).unwrap();
    assert!(p.notes(&Value::Null).is_empty());
    assert!(!offered(p.as_ref()).contains(&download));
    assert!(p
        .launch(&Value::Null, "module:.", DOWNLOAD_WRAPPER)
        .is_none());
    std::fs::remove_file(&script).unwrap();
    let p = load_choosing(root, on_path).unwrap();
    assert!(p.notes(&Value::Null).is_empty());
    assert!(!offered(p.as_ref()).contains(&download));
}

/// The scratch homes a live test gives every JVM, so that nothing is
/// written into the account's real home (a JVM's `user.home` is the
/// account's, not `HOME`).
fn jvm_env(cmd: &mut Command, home: &Path) {
    let opt = format!("-Duser.home={}", home.display());
    cmd.env("JAVA_TOOL_OPTIONS", &opt)
        .env("MAVEN_OPTS", &opt)
        .env("HOME", home)
        .env("MAVEN_USER_HOME", home.join(".m2"));
}

/// Maven itself on a two-module project with a type error, offline
/// against the local repository `WEEP_TEST_MAVEN_REPO` names (one holding
/// Maven's default lifecycle plugins: Maven core has none, so an offline
/// build needs them there); skipped without `mvn` on `PATH` or the
/// variable. The row the tree's "compile" starts, run as the app would,
/// its lines read as the run tab reads them.
#[test]
fn real_maven_builds_a_row_and_its_errors_are_read() {
    let Some(repo) = std::env::var_os("WEEP_TEST_MAVEN_REPO") else {
        eprintln!("skipped: WEEP_TEST_MAVEN_REPO names no local repository with Maven's plugins");
        return;
    };
    if crate::program::on_path("mvn").is_none() {
        eprintln!("skipped: no mvn on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = real(dir.path()).join("p");
    let home = real(dir.path()).join("home");
    std::fs::create_dir_all(&home).unwrap();
    write(
        &root,
        "pom.xml",
        r#"<project><modelVersion>4.0.0</modelVersion><groupId>demo</groupId><artifactId>m1</artifactId><version>1.0</version><packaging>pom</packaging>
<properties><maven.compiler.release>21</maven.compiler.release><project.build.sourceEncoding>UTF-8</project.build.sourceEncoding></properties>
<modules><module>core</module><module>app</module></modules></project>"#,
    );
    for m in ["core", "app"] {
        write(&root, &format!("{m}/pom.xml"), &format!("<project><modelVersion>4.0.0</modelVersion><parent><groupId>demo</groupId><artifactId>m1</artifactId><version>1.0</version></parent><artifactId>{m}</artifactId></project>"));
    }
    write(
        &root,
        "core/src/main/java/demo/Core.java",
        "package demo;\npublic class Core {}\n",
    );
    write(
        &root,
        "app/src/main/java/demo/App.java",
        "package demo;\npublic class App {\n  void f() {\n    int x = \"no\";\n  }\n}\n",
    );
    let project = load(&root).unwrap();
    let choices = project.choices(&|_| None, None);
    let row = project
        .launch(&choices, "phase:.:compile", "run")
        .unwrap()
        .row;
    let (program, args) = line(&row);
    let mut cmd = Command::new(program);
    cmd.args(args)
        .arg("-o")
        .arg("-B")
        .arg(format!("-Dmaven.repo.local={}", Path::new(&repo).display()))
        .current_dir(row["workingDir"].as_str().unwrap());
    jvm_env(&mut cmd, &home);
    let out = cmd.output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success(), "{text}");
    let found: Vec<_> = text
        .lines()
        .filter_map(|l| crate::TEXT_LINES.read(l, &root))
        .collect();
    assert!(!found.is_empty(), "{text}");
    let d = &found[0];
    assert_eq!(
        Path::new(&d.spans[0].file_name),
        root.join("app/src/main/java/demo/App.java")
    );
    assert_eq!((d.spans[0].line_start, d.spans[0].column_start), (4, 13));
    assert!(d.message.contains("incompatible types"), "{}", d.message);
    // Nothing of Maven's in the real home: the scratch one has it.
    assert!(!root.join(".m2").exists());
}
