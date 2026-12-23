use super::*;
use std::time::Duration;

fn row(value: Value) -> RunConfig {
    serde_json::from_value(value).unwrap()
}

fn write(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// The line a row resolves to, init scripts written under `scripts`.
fn line(row: &RunConfig, root: &Path, scripts: &Path) -> Line {
    let x = |t: &str| crate::config::expand_variables(t, root, None);
    line_with_scripts_in(row, root, &x, scripts).unwrap()
}

#[test]
fn the_four_types_are_this_modules() {
    for kind in [GRADLE, MAVEN, MAVEN_RUN, SOURCE_RUN] {
        assert!(is_row(kind), "{kind}");
    }
    for kind in ["jps-run", "jps-build", "kmp-app", "go", ""] {
        assert!(!is_row(kind), "{kind}");
    }
}

#[test]
fn a_gradle_row_is_its_init_scripts_its_tasks_and_its_args() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let scripts = root.join("cache/gradle-init");
    // Fleet's own example: `tasks` and `args` as arrays.
    let build =
        row(json!({"type": "gradle", "name": "Build", "tasks": ["build"], "args": ["--info"]}));
    let l = line(&build, root, &scripts);
    assert_eq!(
        (l.program.as_str(), l.args.clone()),
        ("gradle", vec!["build".to_string(), "--info".into()])
    );
    // `tasks` as one string of words; `--args` after the task it is for.
    let run = row(json!({
        "type": "gradle",
        "name": "r",
        "tasks": ":app:run",
        "args": ["--args=one two"],
        "initScripts": {"my init": "allprojects { repositories { mavenLocal() } }", "b": "// $PROJECT_DIR$"},
    }));
    let l = line(&run, root, &scripts);
    assert_eq!(l.args[0], "--init-script");
    assert_eq!(l.args[2], "--init-script");
    assert_eq!(&l.args[4..], [":app:run", "--args=one two"]);
    let first = PathBuf::from(&l.args[1]);
    assert_eq!(first.parent(), Some(scripts.as_path()));
    let name = first.file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        name.starts_with("my_init-") && name.ends_with(".gradle"),
        "{name}"
    );
    assert_eq!(
        std::fs::read_to_string(&first).unwrap(),
        "allprojects { repositories { mavenLocal() } }"
    );
    // A script's text is written as it is: `$` is Groovy's.
    assert_eq!(
        std::fs::read_to_string(&l.args[3]).unwrap(),
        "// $PROJECT_DIR$"
    );
    // The same text again: the same file, left alone.
    assert_eq!(line(&run, root, &scripts).args[1], l.args[1]);
    // No `--offline`, no `--no-daemon`: a run is the user's act.
    assert!(!l
        .args
        .iter()
        .any(|a| a == "--offline" || a == "--no-daemon"));
}

/// The join's one rule (`program`): a row's program is the build's
/// wrapper only once its distribution is downloaded; with a `gradle` or
/// `mvn` on `PATH` an undownloaded wrapper is passed over, and with none
/// it is the program all the same.
#[test]
fn the_wrapper_of_the_build_is_the_program_once_downloaded() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let home = root.join("user-home");
    write(root, "settings.gradle", "include 'app'\n");
    write(root, "app/build.gradle", "plugins { id 'application' }\n");
    write(root, "gradlew", "#!/bin/sh\n");
    write(
        root,
        "gradle/wrapper/gradle-wrapper.properties",
        "distributionUrl=https\\://services.gradle.org/distributions/gradle-8.14.4-bin.zip\n",
    );
    // The build's root is where the wrapper is looked for.
    let build = gradle_root(&root.join("app"));
    assert_eq!(build, root);
    let on_path = program_line(program::gradle_with(&build, Some(&home), true));
    assert_eq!(
        (on_path.program.as_str(), on_path.args.len()),
        ("gradle", 0)
    );
    let l = program_line(program::gradle_with(&build, Some(&home), false));
    // An unpacked wrapper without its mode runs through `sh`.
    #[cfg(unix)]
    {
        assert_eq!(l.program, "sh");
        assert_eq!(l.args[0], root.join("gradlew").display().to_string());
        use std::os::unix::fs::PermissionsExt;
        let script = root.join("gradlew");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        write(
            &home,
            "wrapper/dists/gradle-8.14.4-bin/h/gradle-8.14.4/bin/gradle",
            "",
        );
        let l = program_line(program::gradle_with(&build, Some(&home), true));
        assert_eq!(l.program, script.display().to_string());
        assert!(l.args.is_empty());
    }
    let _ = l;
    // Maven's wrapper: in the module's folder or one above it in the reactor.
    write(root, "m/pom.xml", "<project/>");
    write(root, "m/core/pom.xml", "<project/>");
    write(root, &format!("m/{MAVEN_WRAPPER}"), "#!/bin/sh\n");
    assert_eq!(maven_wrapper_dir(&root.join("m/core")), root.join("m"));
    let l = program_line(program::maven_with(
        &root.join("m"),
        None,
        Some(&home),
        false,
    ));
    assert!(
        l.program.ends_with(MAVEN_WRAPPER)
            || l.args.first().is_some_and(|a| a.ends_with(MAVEN_WRAPPER))
    );
    let l = program_line(program::maven_with(
        &root.join("m"),
        None,
        Some(&home),
        true,
    ));
    assert_eq!(l.program, "mvn");
    // A folder outside the reactor finds none.
    write(root, "lone/pom.xml", "<project/>");
    assert_eq!(maven_wrapper_dir(&root.join("lone")), root.join("lone"));
    let l = line(
        &row(json!({"type": "maven", "name": "q", "workingDir": "lone"})),
        root,
        &root.join("s"),
    );
    assert_eq!(l.program, "mvn");
    assert!(l.args.is_empty());
}

/// Fleet's `maven.home` and `maven.user.settings`, told by the app for a
/// workspace, reach a `maven` and a `maven-run` row's line; a row that
/// names its own settings file keeps it.
#[test]
fn fleets_maven_keys_reach_a_rows_line() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "pom.xml", "<project/>");
    let mvn = if cfg!(windows) {
        "bin/mvn.cmd"
    } else {
        "bin/mvn"
    };
    write(root, &format!("maven-home/{mvn}"), "");
    program::set_maven(
        root,
        program::MavenSettings {
            home: Some(root.join("maven-home").display().to_string()),
            user_settings: Some("/etc/maven/corp.xml".into()),
        },
    );
    let goals = row(json!({"type": "maven", "name": "p", "tasks": ["package"]}));
    let l = line(&goals, root, &root.join("s"));
    assert_eq!(Path::new(&l.program), root.join("maven-home").join(mvn));
    assert_eq!(l.args, ["package", "-s", "/etc/maven/corp.xml"]);
    let own = row(
        json!({"type": "maven", "name": "p", "tasks": ["package"], "args": ["-s", "mine.xml"]}),
    );
    assert_eq!(
        line(&own, root, &root.join("s")).args,
        ["package", "-s", "mine.xml"]
    );
    let run = row(json!({"type": "maven-run", "name": "r", "mainClass": "demo.App"}));
    assert_eq!(
        line(&run, root, &root.join("s")).args,
        [
            "-s",
            "/etc/maven/corp.xml",
            "compile",
            "exec:java",
            "-Dexec.mainClass=demo.App"
        ]
    );
    program::set_maven(root, program::MavenSettings::default());
}

/// The network rule's second half (`docs/java.md`, "The network"): what a
/// click starts gets nothing of the servers' guard. No row's line says
/// `--offline`, `-o` or `--no-daemon`, and none sets `JAVA_TOOL_OPTIONS`:
/// a run, a test, a build tool's task and a coverage run are the user's
/// own, as their shell's.
#[test]
fn a_click_adds_nothing_of_the_servers_guard() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "pom.xml", "<project/>");
    write(root, "Hello.java", "class Hello {}\n");
    let mut rows = vec![
        row(json!({"type": "gradle", "name": "g", "tasks": ["run"]})),
        row(json!({"type": "maven", "name": "m", "tasks": ["package"]})),
        row(json!({"type": "maven-run", "name": "r", "mainClass": "demo.App"})),
        row(json!({"type": "java-source-run", "name": "s", "sourceFile": "Hello.java"})),
    ];
    rows.extend(crate::testing::gradle::test_row(
        "t",
        root,
        "test",
        Some("demo.ATest"),
    ));
    rows.extend(crate::testing::surefire::test_row(
        "t",
        root,
        root,
        Some("demo.ATest"),
    ));
    assert_eq!(rows.len(), 6);
    let guard = weep_toolchain::jvm::offline_option();
    let mut lines: Vec<Vec<String>> = Vec::new();
    for row in &rows {
        let command = row.command(root, None).unwrap();
        assert!(
            !command
                .env
                .iter()
                .any(|(name, _)| name == "JAVA_TOOL_OPTIONS"),
            "{}: {:?}",
            row.kind,
            command.env
        );
        lines.push(command.args);
    }
    // A coverage run's lines too.
    lines.push(crate::testing::jacoco::gradle_args(
        &["test".to_string()],
        Path::new("/c/init.gradle"),
        Path::new("/c/report"),
    ));
    lines.push(crate::testing::jacoco::maven_args(&["test".to_string()]));
    for line in &lines {
        for word in line {
            assert!(
                !matches!(word.as_str(), "--offline" | "-o" | "--no-daemon")
                    && !word.contains(&guard),
                "{line:?}"
            );
        }
    }
}

#[test]
fn a_maven_run_row_is_compile_and_the_exec_plugin() {
    let root = Path::new("/w");
    let scripts = Path::new("/nowhere");
    let r = row(json!({
        "type": "maven-run",
        "name": "app",
        "mainClass": "demo.App",
        "module": "app",
        "args": ["I", "love Fleet", "say \"hi\""],
    }));
    let l = line(&r, root, scripts);
    assert_eq!(l.program, "mvn");
    assert_eq!(
        l.args,
        [
            "--projects",
            "app",
            "compile",
            "exec:java",
            "-Dexec.mainClass=demo.App",
            "-Dexec.args=I \"love Fleet\" 'say \"hi\"'",
        ]
    );
    let bare = row(json!({"type": "maven-run", "name": "b", "mainClass": "App"}));
    assert_eq!(
        line(&bare, root, scripts).args,
        ["compile", "exec:java", "-Dexec.mainClass=App"]
    );
    let none = row(json!({"type": "maven-run", "name": "n"}));
    let x = |t: &str| t.to_string();
    let err = line_with_scripts_in(&none, root, &x, scripts).unwrap_err();
    assert!(err.contains("mainClass"), "{err}");
    // A plain `maven` row: Fleet's example.
    let goals = row(
        json!({"type": "maven", "name": "Maven Run Task", "args": ["--debug", "--fail-at-end"], "tasks": ["clean", "failsafe:integration-test"]}),
    );
    assert_eq!(
        line(&goals, root, scripts).args,
        [
            "clean",
            "failsafe:integration-test",
            "--debug",
            "--fail-at-end"
        ]
    );
}

#[test]
fn a_java_source_run_row_is_java_on_the_file() {
    let root = Path::new("/w");
    // Fleet's own example: an option of two words in one element.
    let r = row(json!({
        "type": "java-source-run",
        "name": "Run Java App",
        "workingDir": "$PROJECT_DIR$",
        "sourceFile": "JavaApp.java",
        "options": ["-Dtrace=true", "--source 10", "-Dwhere=$PROJECT_DIR$"],
        "args": ["I", "love", "Fleet"],
    }));
    let l = line(&r, root, Path::new("/nowhere"));
    assert_eq!(l.program, "java");
    assert_eq!(
        l.args,
        [
            "-Dtrace=true",
            "--source",
            "10",
            "-Dwhere=/w",
            "JavaApp.java",
            "I",
            "love",
            "Fleet"
        ]
    );
    let c = r.command(root, None).unwrap();
    assert_eq!(c.cwd, root);
    assert_eq!(
        c.display,
        "java -Dtrace=true --source 10 -Dwhere=/w JavaApp.java I love Fleet"
    );
    let none = row(json!({"type": "java-source-run", "name": "n"}));
    assert!(none.command(root, None).unwrap_err().contains("sourceFile"));
}

#[test]
fn a_gradle_build_file_is_read_for_its_application() {
    let groovy = "plugins {\n    id 'java'\n    id 'application'\n}\n\napplication {\n    mainClass = 'demo.App'\n}\n";
    assert_eq!(
        gradle_app(groovy),
        GradleApp {
            application: true,
            main_class: Some("demo.App".into())
        }
    );
    let kts = "plugins {\n    kotlin(\"jvm\") version \"2.3.0\"\n    application\n}\napplication {\n    mainClass.set(\"demo.AppKt\")\n}\n";
    let app = gradle_app(kts);
    assert!(app.application);
    assert_eq!(app.main_class.as_deref(), Some("demo.AppKt"));
    let old = "apply plugin: 'application'\nmainClassName = \"demo.Old\"\n";
    let app = gradle_app(old);
    assert!(app.application);
    assert_eq!(app.main_class.as_deref(), Some("demo.Old"));
    for one_line in [
        "plugins { id(\"application\") }\n",
        "plugins { application }\n",
        "plugins { id 'java'; id 'application' }\n",
        "plugins {\n    `application`\n}\n",
        "apply(plugin = \"application\")\n",
    ] {
        assert!(gradle_app(one_line).application, "{one_line}");
    }
    // Another plugin's id that ends in the word, a call's name: none.
    assert!(!gradle_app("plugins { id 'org.example.application' }\n").application);
    assert!(!gradle_app("myplugins { application }\n").application);
    // Commented out, a library, a computed class: none.
    let commented = "plugins {\n    id 'java'\n    // id 'application'\n    /* application */\n}\n";
    assert!(!gradle_app(commented).application);
    assert_eq!(
        gradle_app("plugins { id 'java-library' }\n"),
        GradleApp::default()
    );
    let computed = "plugins { id 'application' }\napplication { mainClass = \"${group}.App\" }\n";
    assert_eq!(gradle_app(computed).main_class, None);
}

#[test]
fn a_pom_is_read_for_its_main_class_and_its_name() {
    let pom = "<project>\n  <parent><artifactId>parent</artifactId></parent>\n  <artifactId>app</artifactId>\n  <properties>\n    <exec.mainClass>demo.App</exec.mainClass>\n  </properties>\n</project>\n";
    assert_eq!(pom_main_class(pom).as_deref(), Some("demo.App"));
    assert_eq!(pom_artifact(pom).as_deref(), Some("app"));
    let plugin = "<project><artifactId>x</artifactId><build><plugins><plugin>\n<artifactId>exec-maven-plugin</artifactId>\n<configuration><mainClass>${main}</mainClass></configuration>\n</plugin></plugins></build><properties><main>demo.Main</main></properties></project>";
    assert_eq!(pom_main_class(plugin).as_deref(), Some("demo.Main"));
    let commented =
        "<project><!-- <mainClass>no.Such</mainClass> --><artifactId>y</artifactId></project>";
    assert_eq!(pom_main_class(commented), None);
    assert_eq!(pom_main_class("<project/>"), None);
}

#[test]
fn a_gradle_projects_path_is_its_folder_below_the_build() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "settings.gradle.kts", "include(\"libs:core\")\n");
    write(root, "build.gradle.kts", "");
    write(root, "libs/core/build.gradle.kts", "");
    let (project, build) = gradle_project_of(&root.join("libs/core/src/main/java/a")).unwrap();
    assert_eq!(
        (project.as_path(), build.as_path()),
        (root.join("libs/core").as_path(), root)
    );
    assert_eq!(gradle_path(&project, &build), ":libs:core");
    assert_eq!(gradle_path(root, root), ":");
    // A project with no settings file in its folder or above is its own
    // build.
    let other = tempfile::tempdir().unwrap();
    write(other.path(), "alone/build.gradle", "");
    assert_eq!(
        gradle_root(&other.path().join("alone/src")),
        other.path().join("alone")
    );
}

/// A workspace holding each kind of project the icons and the offered
/// rows tell apart.
fn workspace(root: &Path) {
    // A Gradle build: an application and a library.
    write(
        root,
        "g/settings.gradle",
        "rootProject.name = 'shop'\ninclude 'app', 'lib'\n",
    );
    write(
        root,
        "g/app/build.gradle",
        "plugins {\n    id 'application'\n}\napplication {\n    mainClass = 'demo.App'\n}\n",
    );
    write(
        root,
        "g/lib/build.gradle",
        "plugins { id 'java-library' }\n",
    );
    // A Maven reactor with a module naming its main class.
    write(
        root,
        "m/pom.xml",
        "<project><artifactId>parent</artifactId><modules><module>app</module></modules></project>",
    );
    write(root, "m/app/pom.xml", "<project><artifactId>cli</artifactId><properties><exec.mainClass>demo.Cli</exec.mainClass></properties></project>");
    // A single-project Gradle application in Kotlin.
    write(
        root,
        "k/build.gradle.kts",
        "plugins { application }\napplication { mainClass.set(\"demo.AppKt\") }\n",
    );
    // A build's output, never read.
    write(
        root,
        "g/app/build/tmp/build.gradle",
        "plugins { id 'application' }\n",
    );
}

const FILES: &[&str] = &[
    "g/settings.gradle",
    "g/app/build.gradle",
    "g/lib/build.gradle",
    "m/pom.xml",
    "m/app/pom.xml",
    "k/build.gradle.kts",
    "g/app/build/tmp/build.gradle",
];

#[test]
fn a_run_icon_runs_its_class_through_the_build_it_is_in() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    workspace(root);
    // The application's own main: its `run` task, from the build's root.
    let app = launch_of(
        &root.join("g/app/src/main/java/demo/App.java"),
        root,
        "demo.App",
    )
    .unwrap();
    assert_eq!(
        app,
        json!({"type": "gradle", "name": "App", "tasks": [":app:run"], "workingDir": "g"})
    );
    // Another class of it, and a library's: a task of WEEP's init script.
    let other = launch_of(
        &root.join("g/lib/src/main/java/demo/Tool.java"),
        root,
        "demo.Tool",
    )
    .unwrap();
    assert_eq!(other["tasks"], json!([":lib:Tool.main"]));
    let script = other["initScripts"]["run-main"].as_str().unwrap();
    assert!(script.contains("p.path == ':lib'"), "{script}");
    assert!(
        script.contains("register('Tool.main', JavaExec)"),
        "{script}"
    );
    assert!(
        script.contains("p.sourceSets.main.runtimeClasspath"),
        "{script}"
    );
    assert!(script.contains("mainClass.set('demo.Tool')"), "{script}");
    // A main among the tests: the test source set's class path.
    let test = launch_of(
        &root.join("g/app/src/test/java/demo/Probe.java"),
        root,
        "demo.Probe",
    )
    .unwrap();
    assert!(test["initScripts"]["run-main"]
        .as_str()
        .unwrap()
        .contains("sourceSets.test."));
    // Kotlin's facade class in a single-project build.
    let kt = launch_of(
        &root.join("k/src/main/kotlin/demo/App.kt"),
        root,
        "demo.AppKt",
    )
    .unwrap();
    assert_eq!(
        kt,
        json!({"type": "gradle", "name": "AppKt", "tasks": ["run"], "workingDir": "k"})
    );
    // A Maven module: `maven-run` from the reactor's root.
    let cli = launch_of(
        &root.join("m/app/src/main/java/demo/Cli.java"),
        root,
        "demo.Cli",
    )
    .unwrap();
    assert_eq!(
        cli,
        json!({"type": "maven-run", "name": "Cli", "mainClass": "demo.Cli", "module": "app", "workingDir": "m"})
    );
    // A Java file in no build: `java` on the file, in its folder.
    let lone = launch_of(&root.join("scripts/Hello.java"), root, "Hello").unwrap();
    assert_eq!(
        lone,
        json!({"type": "java-source-run", "name": "Hello", "sourceFile": "Hello.java", "workingDir": "scripts"})
    );
    // A Kotlin file in no build: nothing compiles it.
    assert_eq!(
        launch_of(&root.join("scripts/hello.kt"), root, "HelloKt"),
        None
    );
}

#[test]
fn rows_are_offered_per_build_file_that_runs_something() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    workspace(root);
    let offered = offered_rows(root, FILES, &[]);
    let seen: Vec<(&str, &str)> = offered
        .iter()
        .map(|r| (r.kind.as_str(), r.name.as_str()))
        .collect();
    assert_eq!(
        seen,
        [("gradle", "app"), ("gradle", "k"), ("maven-run", "cli")]
    );
    assert_eq!(offered[0].rest["tasks"], json!([":app:run"]));
    assert_eq!(offered[0].working_dir.as_deref(), Some("g"));
    assert_eq!(offered[2].rest["module"], "app");
    assert_eq!(offered[2].working_dir.as_deref(), Some("m"));
    // run.json's rows that run the same take their places, however
    // written: the task by its full path or from the project's folder.
    let existing = [
        row(json!({"type": "gradle", "name": "mine", "tasks": ["run"], "workingDir": "g/app"})),
        row(json!({"type": "maven-run", "name": "x", "mainClass": "demo.Cli"})),
        row(json!({"type": "command", "name": "k", "program": "true"})),
    ];
    assert!(offered_rows(root, FILES, &existing).is_empty());
    let full = [row(
        json!({"type": "gradle", "name": "z", "tasks": [":app:run"], "workingDir": "g"}),
    )];
    assert_eq!(offered_rows(root, FILES, &full).len(), 2);
    // Two applications of one name: each by its folder.
    write(root, "h/app/build.gradle", "plugins { id 'application' }\n");
    write(root, "h/settings.gradle", "include 'app'\n");
    let more: Vec<&str> = FILES
        .iter()
        .copied()
        .chain(["h/app/build.gradle"])
        .collect();
    let names: Vec<String> = offered_rows(root, &more, &[])
        .into_iter()
        .map(|r| r.name)
        .collect();
    assert_eq!(names, ["app (g/app)", "app (h/app)", "k", "cli"]);
}

// ---- against the real tools -----------------------------------------------------

/// A tool on `PATH` (Windows' `.cmd`, `.bat` and `.exe` tried: `mvn.cmd`,
/// `gradle.bat`, `java.exe`), else `None` with the test's skip said.
fn on_path(program: &str) -> Option<PathBuf> {
    let found = program::on_path(program);
    if found.is_none() {
        eprintln!("skipped: no {program} on PATH");
    }
    found
}

/// A JVM tool's environment inside `home`: every JVM's home, Gradle's and
/// Maven's folders there, never the user's (a JVM's home is the passwd
/// entry's, not `HOME`).
fn jvm_env(home: &Path) -> Vec<(String, String)> {
    let h = home.display();
    vec![
        ("HOME".into(), h.to_string()),
        ("JAVA_TOOL_OPTIONS".into(), format!("-Duser.home={h}")),
        (
            "MAVEN_OPTS".into(),
            format!("-Duser.home={h} -Dmaven.repo.local={h}/m2"),
        ),
        ("GRADLE_USER_HOME".into(), format!("{h}/gradle")),
        ("GRADLE_OPTS".into(), format!("-Duser.home={h}")),
    ]
}

/// Runs a row's command with `env` over it; its exit and its output.
fn run(
    command: &crate::Command,
    env: &[(String, String)],
    limit: Duration,
) -> (Option<i32>, String) {
    // Through the resolver, as a run starts it: on Windows a bare `gradle`
    // or `mvn` is named as its `gradle.bat` or `mvn.cmd` on `PATH`.
    let mut process = weep_toolchain::command(&command.program, &command.args, &command.cwd);
    process
        .current_dir(&command.cwd)
        .stdin(std::process::Stdio::null());
    for (k, v) in command.env.iter().chain(env) {
        process.env(k, v);
    }
    let child = process
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id();
    // Killed at the limit, and only while it is still ours to kill.
    let (done, ended) = std::sync::mpsc::channel::<()>();
    let watch = std::thread::spawn(move || {
        if ended.recv_timeout(limit).is_err() {
            #[cfg(unix)]
            unsafe {
                libc::kill(pid as i32, libc::SIGKILL);
            }
            // Windows: the tree of the process this test started.
            #[cfg(windows)]
            let _ = std::process::Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .output();
            #[cfg(not(any(unix, windows)))]
            let _ = pid;
        }
    });
    let out = child.wait_with_output().unwrap();
    let _ = done.send(());
    let _ = watch.join();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.code(), text)
}

/// A row's command with its init scripts written under `scripts` (never
/// WEEP's real cache folder), as `RunConfig::command` makes it.
fn command_in(r: &RunConfig, root: &Path, scripts: &Path) -> crate::Command {
    let x = |t: &str| t.to_string();
    let line = line_with_scripts_in(r, root, &x, scripts).unwrap();
    let (cwd, env) = r.place(root, None, None);
    crate::Command {
        display: line.args.join(" "),
        program: line.program,
        args: line.args,
        cwd,
        env,
    }
}

/// The major version of the `java` on `PATH` (`java -version`).
fn java_major(java: &Path, env: &[(String, String)]) -> Option<u32> {
    let out = std::process::Command::new(java)
        .arg("-version")
        .envs(env.iter().cloned())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    let quoted = text.split('"').nth(1)?;
    let first = quoted.split(['.', '-', '+']).next()?;
    first.parse().ok()
}

/// Whether the JDK a real `gradle` starts on (`JAVA_HOME`'s, else `PATH`'s,
/// as its launcher reads them) is one a current Gradle runs on: 17 or
/// newer. Said when not, so a skipped test is seen.
fn gradles_java_runs_it(env: &[(String, String)]) -> bool {
    let java = std::env::var_os("JAVA_HOME")
        .filter(|home| !home.is_empty())
        .map(|home| Path::new(&home).join("bin").join("java"))
        .or_else(|| on_path("java"));
    let major = java.and_then(|java| java_major(&java, env));
    if major.is_some_and(|major| major >= 17) {
        return true;
    }
    eprintln!("skipped: gradle's java is {major:?}, older than Gradle runs on");
    false
}

/// `java-source-run` against the real `java` (skipped without one on
/// `PATH`): a class's `main` with its arguments, Java 25's compact source
/// file (with `--enable-preview --source <N>` as the row's `options`
/// before 25), and from Java 22 a program of two files (JEP 458).
#[test]
fn the_real_java_runs_a_source_file() {
    let Some(java) = on_path("java") else { return };
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("w");
    let env = jvm_env(&dir.path().join("home"));
    let Some(major) = java_major(&java, &env) else {
        eprintln!("skipped: no version from java -version");
        return;
    };
    write(&root, "scripts/Hello.java", "public class Hello {\n    public static void main(String[] args) {\n        System.out.println(\"hello \" + String.join(\"|\", args));\n    }\n}\n");
    let tree_class = "Hello";
    let launch = launch_of(&root.join("scripts/Hello.java"), &root, tree_class).unwrap();
    let mut r = row(launch);
    r.args = vec!["one".into(), "two three".into()];
    let command = r.command(&root, None).unwrap();
    assert_eq!(command.cwd, root.join("scripts"));
    let (code, out) = run(&command, &env, Duration::from_secs(60));
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("hello one|two three"), "{out}");

    // Instance `main` in a class of no name came as a preview in Java 21.
    if major < 21 {
        eprintln!("skipped the compact source file and two files: java {major}");
        return;
    }
    write(&root, "Compact.java", "void main() {\n    System.out.println(\"compact \" + greeting());\n}\n\nString greeting() { return \"main\"; }\n");
    let mut r = row(launch_of(&root.join("Compact.java"), &root, "Compact").unwrap());
    if major < 25 {
        r.rest.insert(
            "options".into(),
            json!([format!("--enable-preview --source {major}")]),
        );
    }
    let (code, out) = run(
        &r.command(&root, None).unwrap(),
        &env,
        Duration::from_secs(60),
    );
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("compact main"), "{out}");

    if major >= 22 {
        write(&root, "multi/demo/Main.java", "package demo;\npublic class Main {\n    public static void main(String[] a) { System.out.println(Helper.word()); }\n}\n");
        write(
            &root,
            "multi/demo/Helper.java",
            "package demo;\nclass Helper { static String word() { return \"from two files\"; } }\n",
        );
        let r = row(launch_of(&root.join("multi/demo/Main.java"), &root, "demo.Main").unwrap());
        let (code, out) = run(
            &r.command(&root, None).unwrap(),
            &env,
            Duration::from_secs(60),
        );
        assert_eq!(code, Some(0), "{out}");
        assert!(out.contains("from two files"), "{out}");
    } else {
        eprintln!("skipped JEP 458's two files: java {major}");
    }
}

/// A Gradle build of no dependency, run offline by the real `gradle`
/// (skipped without one on `PATH`; `--no-daemon` added by the test, so no
/// daemon is left): the offered row runs the application's `run` with its
/// `--args`, and a run icon on another class runs it through WEEP's init
/// script, also a test class's.
#[test]
fn the_real_gradle_runs_the_offered_row_and_an_icons_class() {
    let Some(_gradle) = on_path("gradle") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("w");
    let env = jvm_env(&dir.path().join("home"));
    if !gradles_java_runs_it(&env) {
        return;
    }
    let scripts = dir.path().join("cache/gradle-init");
    write(
        &root,
        "shop/settings.gradle",
        "rootProject.name = 'shop'\ninclude 'app'\n",
    );
    write(
        &root,
        "shop/app/build.gradle",
        "plugins {\n    id 'application'\n}\n\napplication {\n    mainClass = 'demo.App'\n}\n",
    );
    write(&root, "shop/app/src/main/java/demo/App.java", "package demo;\n\npublic class App {\n    public static void main(String[] args) {\n        System.out.println(\"app says \" + String.join(\"|\", args));\n    }\n}\n");
    write(&root, "shop/app/src/main/java/demo/Other.java", "package demo;\n\npublic class Other {\n    public static void main(String[] args) {\n        System.out.println(\"other says \" + String.join(\"|\", args) + \" \" + new App().getClass().getSimpleName());\n    }\n}\n");
    write(&root, "shop/app/src/test/java/demo/Probe.java", "package demo;\n\nclass Probe {\n    public static void main(String[] args) {\n        System.out.println(\"probe sees \" + App.class.getSimpleName());\n    }\n}\n");
    let files = ["shop/settings.gradle", "shop/app/build.gradle"];
    let offered = offered_rows(&root, &files, &[]);
    assert_eq!(offered.len(), 1);
    let mut r = offered[0].clone();
    r.args = vec![
        "--no-daemon".into(),
        "--offline".into(),
        "--args=a b".into(),
    ];
    let limit = Duration::from_secs(240);
    let (code, out) = run(&command_in(&r, &root, &scripts), &env, limit);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("app says a|b"), "{out}");

    for (file, class, says) in [
        (
            "shop/app/src/main/java/demo/Other.java",
            "demo.Other",
            "other says x App",
        ),
        (
            "shop/app/src/test/java/demo/Probe.java",
            "demo.Probe",
            "probe sees App",
        ),
    ] {
        let mut r = row(launch_of(&root.join(file), &root, class).unwrap());
        r.args = vec!["--no-daemon".into(), "--offline".into(), "--args=x".into()];
        let (code, out) = run(&command_in(&r, &root, &scripts), &env, limit);
        assert_eq!(code, Some(0), "{out}");
        assert!(out.contains(says), "{out}");
    }
}

/// The folder `WEEP_TEST_JVM_DEPS` names, where the tests that need
/// what Maven Central and Gradle's plugin portal serve keep it (`m2`,
/// `gradle`); `None` with the skip said: without it nothing is fetched.
fn deps_folder() -> Option<PathBuf> {
    let found = std::env::var_os("WEEP_TEST_JVM_DEPS").map(PathBuf::from);
    if found.is_none() {
        eprintln!("skipped: WEEP_TEST_JVM_DEPS names no folder to fetch Maven's and Gradle's plugins into");
    }
    found
}

/// Maven's exec plugin through the real `mvn`, behind
/// `WEEP_TEST_JVM_DEPS` (Maven's plugins come from Maven Central into that
/// folder's `m2`): the offered `maven-run` row of a reactor's module with
/// its arguments, a run icon's row of another class, and a `maven` row.
#[test]
fn the_real_maven_runs_a_main_class_of_a_module() {
    let Some(deps) = deps_folder() else { return };
    if on_path("mvn").is_none() || on_path("java").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("w");
    let mut env = jvm_env(&dir.path().join("home"));
    let repo = deps.join("m2");
    env.retain(|(k, _)| k != "MAVEN_OPTS");
    env.push((
        "MAVEN_OPTS".into(),
        format!(
            "-Duser.home={} -Dmaven.repo.local={}",
            dir.path().join("home").display(),
            repo.display()
        ),
    ));
    let pom = |artifact: &str, packaging: &str, more: &str| {
        format!("<project xmlns=\"http://maven.apache.org/POM/4.0.0\">\n  <modelVersion>4.0.0</modelVersion>\n  <groupId>demo</groupId>\n  <artifactId>{artifact}</artifactId>\n  <version>1.0</version>\n  <packaging>{packaging}</packaging>\n  <properties>\n    <maven.compiler.release>17</maven.compiler.release>\n    <project.build.sourceEncoding>UTF-8</project.build.sourceEncoding>\n{more}  </properties>\n</project>\n")
    };
    write(
        &root,
        "m/pom.xml",
        &pom("parent", "pom", "").replace(
            "</properties>",
            "</properties>\n  <modules><module>cli</module></modules>",
        ),
    );
    write(
        &root,
        "m/cli/pom.xml",
        &pom(
            "cli",
            "jar",
            "    <exec.mainClass>demo.Cli</exec.mainClass>\n",
        ),
    );
    write(&root, "m/cli/src/main/java/demo/Cli.java", "package demo;\npublic class Cli {\n    public static void main(String[] args) { System.out.println(\"cli says \" + String.join(\"|\", args)); }\n}\n");
    write(&root, "m/cli/src/main/java/demo/Second.java", "package demo;\npublic class Second {\n    public static void main(String[] args) { System.out.println(\"second runs\"); }\n}\n");
    let files = ["m/pom.xml", "m/cli/pom.xml"];
    let offered = offered_rows(&root, &files, &[]);
    assert_eq!(offered.len(), 1);
    let mut r = offered[0].clone();
    r.args = vec!["one".into(), "two three".into()];
    let limit = Duration::from_secs(600);
    let (code, out) = run(&r.command(&root, None).unwrap(), &env, limit);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("cli says one|two three"), "{out}");
    let r = row(launch_of(
        &root.join("m/cli/src/main/java/demo/Second.java"),
        &root,
        "demo.Second",
    )
    .unwrap());
    let (code, out) = run(&r.command(&root, None).unwrap(), &env, limit);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("second runs"), "{out}");
    let package = row(
        json!({"type": "maven", "name": "p", "tasks": ["package"], "args": ["-q"], "workingDir": "m"}),
    );
    let (code, out) = run(&package.command(&root, None).unwrap(), &env, limit);
    assert_eq!(code, Some(0), "{out}");
    assert!(root.join("m/cli/target/cli-1.0.jar").is_file(), "{out}");
}

/// Kotlin's `fun main` through the real `gradle` and Kotlin's Gradle
/// plugin, behind `WEEP_TEST_JVM_DEPS` (the plugin and the standard
/// library come from the plugin portal and Maven Central into that
/// folder's `gradle`): the application's row and a run icon's row of
/// another file's facade class.
#[test]
fn the_real_gradle_runs_kotlins_main() {
    let Some(deps) = deps_folder() else { return };
    if on_path("gradle").is_none() || on_path("java").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("w");
    let mut env = jvm_env(&dir.path().join("home"));
    env.retain(|(k, _)| k != "GRADLE_USER_HOME");
    env.push((
        "GRADLE_USER_HOME".into(),
        deps.join("gradle").display().to_string(),
    ));
    let version = std::env::var("WEEP_TEST_KOTLIN_PLUGIN").unwrap_or_else(|_| "2.1.21".into());
    write(
        &root,
        "k/settings.gradle.kts",
        "rootProject.name = \"kt\"\n",
    );
    write(&root, "k/build.gradle.kts", &format!("plugins {{\n    kotlin(\"jvm\") version \"{version}\"\n    application\n}}\n\nrepositories {{ mavenCentral() }}\n\napplication {{\n    mainClass.set(\"demo.AppKt\")\n}}\n"));
    write(&root, "k/src/main/kotlin/demo/App.kt", "package demo\n\nfun main(args: Array<String>) {\n    println(\"kotlin says \" + args.joinToString(\"|\"))\n}\n");
    write(
        &root,
        "k/src/main/kotlin/demo/tool.kt",
        "package demo\n\nfun main() {\n    println(\"tool runs\")\n}\n",
    );
    let offered = offered_rows(&root, &["k/settings.gradle.kts", "k/build.gradle.kts"], &[]);
    assert_eq!(offered.len(), 1);
    let scripts = dir.path().join("cache/gradle-init");
    let limit = Duration::from_secs(600);
    let mut r = offered[0].clone();
    r.args = vec!["--no-daemon".into(), "--args=a b".into()];
    let (code, out) = run(&command_in(&r, &root, &scripts), &env, limit);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("kotlin says a|b"), "{out}");
    let mut r = row(launch_of(
        &root.join("k/src/main/kotlin/demo/tool.kt"),
        &root,
        "demo.ToolKt",
    )
    .unwrap());
    r.args = vec!["--no-daemon".into()];
    let (code, out) = run(&command_in(&r, &root, &scripts), &env, limit);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("tool runs"), "{out}");
}

/// The wrapper rule said in a line (decision 39): only for the line the
/// rule started, only where it is the machine's program in place of a
/// wrapper not downloaded; never for a wrapper's, `java`'s or another
/// program's line.
#[test]
fn a_line_says_the_wrapper_it_passed_over() {
    use program::{How, Program};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "settings.gradle", "");
    write(root, "app/build.gradle", "");
    write(root, "pom.xml", "<project/>");
    let path = |p: &str| Program {
        program: p.into(),
        how: How::Path,
    };
    let gradle_path = |_: &Path| path(GRADLE_PROGRAM);
    let maven_path = |_: &Path, _: Option<&str>| path(MAVEN_PROGRAM);
    let said = |program: &str, args: &[String], dir: &Path| {
        wrapper_notice_with(program, args, dir, &gradle_path, &maven_path)
    };
    // No wrapper: nothing.
    assert_eq!(said("gradle", &[], &root.join("app")), None);
    assert_eq!(said("mvn", &[], root), None);
    // Wrappers whose distributions are not downloaded.
    let gradlew = if cfg!(windows) {
        "gradlew.bat"
    } else {
        "gradlew"
    };
    write(root, gradlew, "");
    write(
        root,
        "gradle/wrapper/gradle-wrapper.properties",
        "distributionUrl=https\\://services.gradle.org/distributions/gradle-8.7-bin.zip\n",
    );
    write(root, MAVEN_WRAPPER, "");
    write(
        root,
        ".mvn/wrapper/maven-wrapper.properties",
        "distributionUrl=https://repo.maven.apache.org/maven2/org/apache/maven/apache-maven/3.9.9/apache-maven-3.9.9-bin.zip\n",
    );
    let tail = |tool: &str| {
        format!(" (the build tool's \u{201c}Download the wrapper's {tool}\u{201d} downloads it)")
    };
    // A project's folder below the build's root: the root's wrapper.
    assert_eq!(
        said("gradle", &["test".into()], &root.join("app")),
        Some(format!(
            "gradle from PATH; this project's wrapper asks for Gradle 8.7, not yet downloaded{}",
            tail("Gradle")
        ))
    );
    assert_eq!(
        said("mvn", &[], root),
        Some(format!(
            "mvn from PATH; this project's wrapper asks for Maven 3.9.9, not yet downloaded{}",
            tail("Maven")
        ))
    );
    // A wrapper's line, `java`'s, another program: nothing.
    let gradlew = root.join(gradlew).display().to_string();
    assert_eq!(said(&gradlew, &[], root), None);
    assert_eq!(said("sh", &[gradlew], root), None);
    assert_eq!(said("java", &["Hello.java".into()], root), None);
    assert_eq!(said("/opt/gradle/bin/gradle", &[], root), None);
    // The rule chose the wrapper (downloaded): nothing.
    let wrapper = |r: &Path| Program {
        program: r.join("gradlew").display().to_string(),
        how: How::Wrapper,
    };
    assert_eq!(
        wrapper_notice_with("gradle", &[], root, &wrapper, &maven_path),
        None
    );
}

/// "Download the wrapper's Gradle": a `command` row running the wrapper
/// once with `--version` in the build's root, nothing of the servers'
/// guard on it, no `--offline`.
#[test]
fn the_wrapper_download_row_runs_the_wrapper_once() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "gradlew", "");
    let script = root.join("gradlew");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let r = row(wrapper_download_row(
        "Download the wrapper's Gradle (demo)",
        &script,
        root,
    ));
    assert_eq!(r.kind, "command");
    let command = r.command(root, None).unwrap();
    assert_eq!(command.program, script.display().to_string());
    assert_eq!(command.args, vec!["--version".to_string()]);
    assert_eq!(command.cwd, root);
    assert!(!command.args.iter().any(|a| a == "--offline" || a == "-o"));
    assert!(!command
        .env
        .iter()
        .any(|(name, _)| name == "JAVA_TOOL_OPTIONS"));
    // A script that lost its mode runs through `sh`.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o644)).unwrap();
        let command = row(wrapper_download_row("d", &script, root))
            .command(root, None)
            .unwrap();
        assert_eq!(command.program, "sh");
        assert_eq!(
            command.args,
            vec![script.display().to_string(), "--version".to_string()]
        );
    }
}
