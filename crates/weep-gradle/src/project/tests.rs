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
/// an `.exe`, and Gradle's is `gradle.bat` (the app's runs name it so
/// through `weep_toolchain::Resolved::spawned`). Elsewhere as it is.
fn spawned(program: String) -> String {
    if cfg!(windows) && !program.contains(['/', '\\']) {
        if let Some(found) = tools::on_path(&program) {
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

fn labels(nodes: &[Node]) -> Vec<String> {
    nodes.iter().map(|n| n.label.clone()).collect()
}

fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let base = real(dir.path());
    let root = base.join("shop");
    let cache = base.join("cache");
    write(
        &root,
        "settings.gradle",
        "rootProject.name = 'shop'\ninclude 'app', 'libs:core'\n",
    );
    write(&root, "app/build.gradle", "plugins { id 'application' }\ndependencies {\n  implementation project(':libs:core')\n  implementation libs.commons.lang3\n  testImplementation 'junit:junit:4.13.2'\n}\napplication { mainClass = 'demo.App' }\n");
    write(
        &root,
        "libs/core/build.gradle.kts",
        "plugins { `java-library` }\n",
    );
    write(&root, "gradle/libs.versions.toml", "[versions]\nlang3 = \"3.12.0\"\n[libraries]\ncommons-lang3 = { module = \"org.apache.commons:commons-lang3\", version.ref = \"lang3\" }\n");
    (dir, root, cache)
}

#[test]
fn a_build_reads_as_its_projects_tasks_and_dependencies() {
    let (_dir, root, cache) = fixture();
    // Read from a subproject's folder or the catalog's, the build answers.
    let project = load_with(&root.join("app"), Some(cache.clone())).unwrap();
    assert_eq!(project.root(), root.as_path());
    assert_eq!(
        load_with(&root.join("gradle"), Some(cache.clone()))
            .unwrap()
            .root(),
        root.as_path()
    );
    for covered in [
        "settings.gradle",
        "app/build.gradle",
        "libs/core/build.gradle.kts",
        "gradle/libs.versions.toml",
    ] {
        assert!(project.covers(&root.join(covered)), "{covered}");
    }
    assert!(!project.covers(&root.join("other/build.gradle")));
    let tree = project.tree(&Value::Null);
    let shop = &tree[0];
    assert_eq!(shop.label, "shop");
    assert_eq!(
        shop.actions
            .iter()
            .map(|a| a.label.as_str())
            .collect::<Vec<_>>(),
        ["Reload project", "Download dependencies"]
    );
    // The root applies no plugin: Gradle's help tasks alone.
    assert_eq!(labels(&shop.children), ["Tasks", "Projects"]);
    assert_eq!(shop.children[0].note, "from the build script");
    let subs = &shop.children[1].children;
    assert_eq!(labels(subs), ["app", "libs"]);
    let app = &subs[0];
    assert_eq!(app.note, ":app");
    let groups = &app.children[0].children;
    assert_eq!(
        labels(groups),
        [
            "application",
            "build",
            "distribution",
            "documentation",
            "help",
            "verification"
        ]
    );
    assert_eq!(labels(&groups[0].children), ["run"]);
    let deps = &app.children[1].children;
    assert_eq!(
        labels(deps),
        ["org.apache.commons:commons-lang3", "junit:junit"]
    );
    assert_eq!(deps[0].note, "3.12.0 · implementation");
    assert_eq!(labels(&subs[1].children[1].children), ["core"]);
    let row = project
        .launch(&Value::Null, "task::app:run", "run")
        .unwrap()
        .row;
    // Fleet's `gradle` row (the join): the task in `tasks`.
    assert_eq!(row["type"], "gradle");
    assert_eq!(row["tasks"], json!([":app:run"]));
    assert_eq!(row["args"], json!([]));
    assert!(row.get("program").is_none());
    assert_eq!(line(&row).1, [":app:run"]);
    assert_eq!(row["workingDir"], root.display().to_string());
    assert_eq!(row["name"], "gradle :app:run");
    let row = project
        .launch(&Value::Null, "task::tasks", "run")
        .unwrap()
        .row;
    assert_eq!(row["tasks"], json!(["tasks"]));
    assert!(project
        .launch(&Value::Null, "task::app:nothing", "run")
        .is_none());
    // Reload: WEEP's init script, written into the cache, and the listing's file.
    let row = project
        .launch(&Value::Null, "project::", "reload")
        .unwrap()
        .row;
    let args: Vec<String> = row["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_string())
        .collect();
    assert_eq!(args[0], "--init-script");
    assert_eq!(
        std::fs::read_to_string(&args[1]).unwrap(),
        tasks::INIT_SCRIPT
    );
    assert_eq!(args[2], "--no-configuration-cache");
    assert_eq!(
        args[3],
        format!("-PweepOut={}", tasks::listing_file(&cache, &root).display())
    );
    assert_eq!(args.len(), 4);
    assert_eq!(row["tasks"], json!(["weepTasks"]));
    let row = project
        .launch(&Value::Null, "project::", "download")
        .unwrap()
        .row;
    assert_eq!(row["tasks"], json!(["weepResolve"]));
    assert!(project.reads_again_after("project::", "reload"));
    assert!(!project.reads_again_after("task::build", "run"));
    assert_eq!(
        project.notes(&Value::Null)[0],
        "Tasks are read from the build scripts; Reload project asks Gradle for all of them"
    );

    // Gradle's own listing, once written: its projects and tasks.
    let listing = format!(
        "weep-gradle-tasks 1\nP\t:\t{r}\tshop\nT\t:\tbuildEnvironment\thelp\tDisplays all buildscript dependencies.\nP\t:app\t{r}/app\tapp\nT\t:app\tcompileJava\t\tCompiles main Java source.\nT\t:app\trun\tapplication\tRuns this project as a JVM application\n",
        r = root.display()
    );
    write(
        &cache,
        tasks::listing_file(&cache, &root)
            .strip_prefix(&cache)
            .unwrap()
            .to_str()
            .unwrap(),
        &listing,
    );
    let project = load_with(&root, Some(cache.clone())).unwrap();
    let tree = project.tree(&Value::Null);
    assert_eq!(labels(&tree[0].children[1].children), ["app"]);
    let app = &tree[0].children[1].children[0];
    assert_eq!(app.children[0].note, "2");
    assert_eq!(labels(&app.children[0].children), ["application", "other"]);
    assert!(project.notes(&Value::Null).is_empty());
    // A script edited after the listing: the text again.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    let f = std::fs::File::options()
        .write(true)
        .open(root.join("app/build.gradle"))
        .unwrap();
    f.set_modified(later).unwrap();
    let project = load_with(&root, Some(cache.clone())).unwrap();
    assert_eq!(
        project.tree(&Value::Null)[0].children[0].note,
        "from the build script"
    );
}

#[test]
fn the_wrapper_is_the_program_once_its_gradle_is_downloaded() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "settings.gradle", "");
    // The wrapper and the distribution's launcher by the system's names
    // (`gradlew.bat` and `bin/gradle.bat` on Windows).
    let (wrapper, launcher) = if cfg!(windows) {
        ("gradlew.bat", "gradle.bat")
    } else {
        ("gradlew", "gradle")
    };
    write(root, wrapper, "#!/bin/sh\n");
    let url = "https://services.gradle.org/distributions/gradle-8.14.4-bin.zip";
    write(
        root,
        "gradle/wrapper/gradle-wrapper.properties",
        &format!("distributionUrl={}\n", url.replace(':', "\\:")),
    );
    assert_eq!(wrapper_url(root).as_deref(), Some(url));
    assert_eq!(wrapper_version(url).as_deref(), Some("8.14.4"));
    let home = root.join("gh");
    assert!(wrapper_installed(url, &home).is_none());
    write(
        &home,
        &format!("wrapper/dists/gradle-8.14.4-bin/3abc/gradle-8.14.4/bin/{launcher}"),
        "",
    );
    assert!(wrapper_installed(url, &home).is_some());
    if tools::on_path("gradle").is_none() {
        let p = program(root);
        assert!(matches!(p.how, How::WrapperDownloads(_)));
        assert_eq!(p.program, root.join(wrapper).display().to_string());
        let project = load_with(root, None).unwrap();
        assert_eq!(
            project.notes(&Value::Null)[1],
            "gradlew downloads Gradle from services.gradle.org on the first click"
        );
    }
}

/// Decision 39: with a wrapper whose Gradle is not downloaded, the root
/// project's row says the machine's Gradle that runs in its place and
/// offers "Download the wrapper's Gradle", which runs the wrapper once
/// (`gradlew --version`) and reads the build again; with the wrapper's
/// Gradle there, neither.
#[test]
fn a_wrapper_not_downloaded_is_said_and_its_download_offered() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "settings.gradle", "rootProject.name = 'demo'\n");
    let script = root.join(if cfg!(windows) {
        "gradlew.bat"
    } else {
        "gradlew"
    });
    write(
        root,
        script.file_name().unwrap().to_str().unwrap(),
        "#!/bin/sh\n",
    );
    write(
        root,
        "gradle/wrapper/gradle-wrapper.properties",
        "distributionUrl=https\\://services.gradle.org/distributions/gradle-8.7-bin.zip\n",
    );
    let chosen = |how: How| {
        let program = match how {
            How::Path => "gradle".to_string(),
            _ => script.display().to_string(),
        };
        move |_: &Path| Program {
            program: program.clone(),
            how: how.clone(),
        }
    };
    let offered = |p: &dyn Project| {
        p.tree(&Value::Null)[0]
            .actions
            .iter()
            .map(|a| (a.id.to_string(), a.label.clone()))
            .collect::<Vec<_>>()
    };
    let download = (
        DOWNLOAD_WRAPPER.to_string(),
        "Download the wrapper's Gradle".to_string(),
    );
    // `PATH`'s Gradle in its place: said, and offered.
    let p = load_choosing(root, None, &chosen(How::Path)).unwrap();
    assert!(p.notes(&Value::Null).contains(
        &"gradle from PATH; this project's wrapper asks for Gradle 8.7, not yet downloaded"
            .to_string()
    ));
    assert!(offered(p.as_ref()).contains(&download));
    let launch = p
        .launch(&Value::Null, "project::", DOWNLOAD_WRAPPER)
        .unwrap();
    assert_eq!(launch.row["type"], "command");
    assert_eq!(launch.row["name"], "Download the wrapper's Gradle (demo)");
    let args: Vec<&str> = launch.row["args"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(args.last(), Some(&"--version"));
    assert!(!args.contains(&"--offline"));
    assert!(p.reads_again_after("project::", DOWNLOAD_WRAPPER));
    // No `gradle` here: the wrapper downloads on any click; offered, and
    // the existing note names the host.
    let p = load_choosing(
        root,
        None,
        &chosen(How::WrapperDownloads(
            "https://services.gradle.org/distributions/gradle-8.7-bin.zip".into(),
        )),
    )
    .unwrap();
    assert!(!p
        .notes(&Value::Null)
        .iter()
        .any(|n| n.contains("from PATH")));
    assert!(offered(p.as_ref()).contains(&download));
    // Downloaded: neither, and the action starts nothing.
    let p = load_choosing(root, None, &chosen(How::Wrapper)).unwrap();
    assert!(!p
        .notes(&Value::Null)
        .iter()
        .any(|n| n.contains("not yet downloaded")));
    assert!(!offered(p.as_ref()).contains(&download));
    assert!(p
        .launch(&Value::Null, "project::", DOWNLOAD_WRAPPER)
        .is_none());
    // No wrapper: neither.
    std::fs::remove_file(&script).unwrap();
    let p = load_choosing(root, None, &chosen(How::Path)).unwrap();
    assert!(!offered(p.as_ref()).contains(&download));
    assert_eq!(p.notes(&Value::Null).len(), 1);
}

/// The scratch homes a live test gives every JVM, so that nothing is
/// written into the account's real home (a JVM's `user.home` is the
/// account's, not `HOME`).
fn jvm_env(cmd: &mut Command, home: &Path) {
    cmd.env(
        "JAVA_TOOL_OPTIONS",
        format!("-Duser.home={}", home.display()),
    )
    .env("GRADLE_USER_HOME", home.join(".gradle"))
    .env("HOME", home);
}

/// Whether the JDK a real `gradle` starts on (`JAVA_HOME`'s, else `PATH`'s,
/// as its launcher reads them) is one a current Gradle runs on: 17 or
/// newer, by its `release` file. Said when not, so a skipped test is seen.
fn gradles_java_runs_it() -> bool {
    let home = std::env::var_os("JAVA_HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            let java = std::fs::canonicalize(tools::on_path("java")?).ok()?;
            Some(java.parent()?.parent()?.to_path_buf())
        });
    let major = home.and_then(|home| {
        let release = std::fs::read_to_string(home.join("release")).ok()?;
        let version = release
            .lines()
            .find_map(|line| line.strip_prefix("JAVA_VERSION="))?;
        version
            .trim_matches('"')
            .split('.')
            .next()?
            .parse::<u32>()
            .ok()
    });
    if major.is_some_and(|major| major >= 17) {
        return true;
    }
    eprintln!("skipped: gradle's java is {major:?}, older than Gradle runs on");
    false
}

/// Gradle itself on a dependency-free two-project build, offline and with
/// no daemon (`--offline --no-daemon` added to the rows the tree starts):
/// "Reload project" lists the projects and tasks through WEEP's init
/// script, the tree reads them, a task's row builds and its `javac` error
/// is read as the run tab reads it. Skipped without `gradle` on `PATH`
/// (and a JDK: the toolchain's or `JAVA_HOME`'s).
#[test]
fn real_gradle_lists_its_tasks_and_a_rows_errors_are_read() {
    if tools::on_path("gradle").is_none() {
        eprintln!("skipped: no gradle on PATH");
        return;
    }
    if !gradles_java_runs_it() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = real(dir.path());
    let (root, cache, home) = (base.join("g1"), base.join("cache"), base.join("home"));
    std::fs::create_dir_all(&home).unwrap();
    write(
        &root,
        "settings.gradle",
        "rootProject.name = 'g1'\ninclude 'app', 'lib'\n",
    );
    write(&root, "app/build.gradle", "plugins { id 'application' }\ndependencies { implementation project(':lib') }\napplication { mainClass = 'demo.App' }\n");
    write(
        &root,
        "lib/build.gradle.kts",
        "plugins { `java-library` }\n",
    );
    write(
        &root,
        "lib/src/main/java/demo/Greeter.java",
        "package demo;\npublic class Greeter { public String hi() { return \"hi\"; } }\n",
    );
    write(&root, "app/src/main/java/demo/App.java", "package demo;\npublic class App {\n    public static void main(String[] args) {\n        System.out.println(new Greeter().hi());\n        int x = \"no\";\n    }\n}\n");
    let project = load_with(&root, Some(cache.clone())).unwrap();
    let run = |row: &Value| {
        let (program, args) = line(row);
        let mut cmd = Command::new(program);
        cmd.args(args)
            .args(["--offline", "--no-daemon", "--console=plain"])
            .current_dir(row["workingDir"].as_str().unwrap());
        jvm_env(&mut cmd, &home);
        cmd.output().unwrap()
    };
    let reload = project
        .launch(&Value::Null, "project::", "reload")
        .unwrap()
        .row;
    let out = run(&reload);
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let project = load_with(&root, Some(cache.clone())).unwrap();
    let tree = project.tree(&Value::Null);
    let subs = &tree[0]
        .children
        .iter()
        .find(|n| n.label == "Projects")
        .unwrap()
        .children;
    assert_eq!(labels(subs), ["app", "lib"]);
    let app_tasks = &subs[0].children[0];
    assert_ne!(app_tasks.note, "from the build script");
    let all: Vec<String> = app_tasks
        .children
        .iter()
        .flat_map(|g| g.children.iter().map(|t| t.label.clone()))
        .collect();
    for t in ["run", "compileJava", "jar", "test", "build"] {
        assert!(all.contains(&t.to_string()), "{t} in {all:?}");
    }
    let row = project
        .launch(&Value::Null, "task::app:compileJava", "run")
        .unwrap()
        .row;
    let out = run(&row);
    assert!(!out.status.success());
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let found: Vec<_> = text
        .lines()
        .filter_map(|l| crate::TEXT_LINES.read(l, &root))
        .collect();
    assert_eq!(found.len(), 1, "{text}");
    let d = &found[0];
    assert_eq!(
        Path::new(&d.spans[0].file_name),
        root.join("app/src/main/java/demo/App.java")
    );
    assert_eq!(d.spans[0].line_start, 5);
    assert_eq!(
        d.message,
        "incompatible types: String cannot be converted to int"
    );
    // "Download dependencies" runs too (nothing to fetch here).
    let out = run(&project
        .launch(&Value::Null, "project::", "download")
        .unwrap()
        .row);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}
