use super::pin::{self, Manager};
use super::*;

/// A fake JDK at `home`: `bin/java`, `bin/javac` and a `release` file.
fn jdk_at(home: &Path, version: &str, implementor: &str) {
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::write(home.join("bin").join(exe("java")), "").unwrap();
    std::fs::write(home.join("bin").join(exe("javac")), "").unwrap();
    std::fs::write(
        home.join("release"),
        format!(
            "IMPLEMENTOR=\"{implementor}\"\nJAVA_RUNTIME_VERSION=\"{version}+7\"\nJAVA_VERSION=\"{version}\"\nOS_NAME=\"Linux\"\n"
        ),
    )
    .unwrap();
}

fn canonical(p: &Path) -> String {
    real_path(p).unwrap().display().to_string()
}

fn v(text: &str) -> JavaVersion {
    JavaVersion::parse(text).unwrap()
}

fn path_of(dirs: &[&Path]) -> Option<OsString> {
    std::env::join_paths(dirs).ok()
}

#[test]
fn java_versions_read_as_the_release_file_and_the_managers_write_them() {
    assert_eq!(v("21.0.13.1"), JavaVersion(vec![21, 0, 13, 1]));
    assert_eq!(v("\"17\""), JavaVersion(vec![17]));
    assert_eq!(v("1.8.0_392"), JavaVersion(vec![8, 0, 392]));
    assert_eq!(v("21.0.2+13"), JavaVersion(vec![21, 0, 2]));
    assert_eq!(v("25-ea"), JavaVersion(vec![25]));
    assert_eq!(v("1.8.0_392").major(), 8);
    assert!(v("21.0.13.1") > v("21.0.2") && v("9") > v("1.8.0_392"));
    assert!(v("21.0.2.1").starts_with(&v("21.0.2")) && v("21.0.9").starts_with(&v("21")));
    assert!(!v("21.0.9").starts_with(&v("21.0.2")) && !v("17").starts_with(&v("17.0.2")));
    assert!(JavaVersion::parse("tem").is_none() && JavaVersion::parse("").is_none());
    assert_eq!(v("21.0.13.1").to_string(), "21.0.13.1");
    // A manager's name holds the version after its vendor's word.
    let name = |n: &str| pin::version_in_name(n).map(|v| v.to_string());
    assert_eq!(name("21.0.2-tem").as_deref(), Some("21.0.2"));
    assert_eq!(name("temurin-21.0.2+13.0.LTS").as_deref(), Some("21.0.2"));
    assert_eq!(name("openjdk64-17.0.2").as_deref(), Some("17.0.2"));
    assert_eq!(name("zulu-21.30.15").as_deref(), Some("21.30.15"));
    assert_eq!(name("corretto"), None);
    // `java -version`'s words.
    assert_eq!(
        version_in_words(
            "openjdk version \"21.0.13\" 2026-11-17\nOpenJDK Runtime Environment (build 21.0.13+2-nixos)\n"
        )
        .as_deref(),
        Some("21.0.13")
    );
    assert_eq!(
        version_in_words("Picked up JAVA_TOOL_OPTIONS: -X\njava version \"1.8.0_392\"\n")
            .as_deref(),
        Some("1.8.0_392")
    );
    assert_eq!(version_in_words("Error: no JVM"), None);
}

/// A home's files say its version and vendor; it is named by its home, a
/// bundle, its `bin` or its `java`, links followed to the home its `java`
/// really lies in (nixpkgs' `bin -> lib/openjdk/bin`).
#[test]
fn a_home_says_its_version_and_vendor_from_its_release_file() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("jdk-21");
    jdk_at(&home, "21.0.5", "Eclipse Adoptium");
    let t = from_folder(&home).unwrap();
    assert_eq!(t.key, canonical(&home));
    // Windows: the home as the tools write it, never `\\?\C:\…` (which
    // `JAVA_HOME`, `gradle.bat` and a JVM's `user.home` do not take).
    assert!(!t.key.starts_with(r"\\?\"), "{}", t.key);
    assert_eq!(t.env, vec![("JAVA_HOME".to_string(), t.key.clone())]);
    assert_eq!(t.kind, "jdk");
    assert_eq!(t.version.as_deref(), Some("21.0.5"));
    assert_eq!(t.label(), "Java 21.0.5");
    assert_eq!(t.tag.as_deref(), Some("Eclipse Adoptium"));
    let bin = Path::new(&t.key).join("bin");
    assert_eq!(t.tool("java"), Some(bin.join(exe("java")).as_path()));
    assert_eq!(t.tool("javac"), Some(bin.join(exe("javac")).as_path()));
    assert_eq!(t.path, vec![bin.clone()]);
    assert_eq!(t.env, vec![("JAVA_HOME".to_string(), t.key.clone())]);
    assert_eq!(from_folder(&bin).unwrap().key, t.key);
    assert_eq!(from_folder(&bin.join(exe("java"))).unwrap().key, t.key);
    // No home, or `/usr` with its `/usr/bin/java`.
    assert!(from_folder(&dir.path().join("none")).is_none());
    let usr = dir.path().join("usr");
    std::fs::create_dir_all(usr.join("bin")).unwrap();
    std::fs::create_dir_all(usr.join("lib/modules")).unwrap();
    std::fs::write(usr.join("bin").join(exe("java")), "").unwrap();
    assert!(from_folder(&usr).is_none());

    // A JRE with no `release` file and no vendor: its runtime image.
    let jre = dir.path().join("jre");
    std::fs::create_dir_all(jre.join("bin")).unwrap();
    std::fs::create_dir_all(jre.join("lib")).unwrap();
    std::fs::write(jre.join("bin").join(exe("java")), "").unwrap();
    std::fs::write(jre.join("lib/modules"), "").unwrap();
    let t = from_folder(&jre).unwrap();
    assert_eq!((t.version, t.tag.as_deref()), (None, Some("JRE")));
    assert_eq!(vendor_name("Azul Systems, Inc."), "Azul Systems");
    assert_eq!(vendor_name("Oracle Corporation"), "Oracle");
    assert_eq!(vendor_name("JetBrains s.r.o."), "JetBrains");

    // macOS: a bundle's `Contents/Home`; Homebrew's keg.
    let bundle = dir.path().join("temurin-17.jdk");
    jdk_at(&bundle.join("Contents/Home"), "17.0.12", "Eclipse Adoptium");
    let t = from_folder(&bundle).unwrap();
    assert_eq!(t.key, canonical(&bundle.join("Contents/Home")));
    let keg = dir.path().join("openjdk@21");
    jdk_at(
        &keg.join("libexec/openjdk.jdk/Contents/Home"),
        "21.0.5",
        "Homebrew",
    );
    assert!(from_folder(&keg).is_some());

    #[cfg(unix)]
    {
        // nixpkgs: the package's `bin` a link into `lib/openjdk/bin`, its
        // `release` file there alone.
        let store = dir.path().join("store/openjdk-21.0.13");
        let real = store.join("lib/openjdk");
        jdk_at(&real, "21.0.13.1", "N/A");
        std::os::unix::fs::symlink("lib/openjdk/bin", store.join("bin")).unwrap();
        let t = from_folder(&store).unwrap();
        assert_eq!(t.key, canonical(&real));
        assert_eq!(t.tag, None, "N/A names no vendor");
        // Gradle's older layout: one home inside the folder.
        let provisioned = dir.path().join("eclipse_adoptium-17-amd64-linux");
        jdk_at(
            &provisioned.join("jdk-17.0.8+7"),
            "17.0.8",
            "Eclipse Adoptium",
        );
        std::fs::write(provisioned.join("provisioned.ok"), "").unwrap();
        assert_eq!(
            from_folder(&provisioned).unwrap().key,
            canonical(&provisioned.join("jdk-17.0.8+7"))
        );
    }
}

/// A machine's JDKs in every place they are kept, each once.
struct Machine {
    _dir: tempfile::TempDir,
    d: PathBuf,
    env: Env,
}

fn machine() -> Machine {
    let dir = tempfile::tempdir().unwrap();
    let d = real_path(dir.path()).unwrap();
    let home = d.join("home");
    let var = |name: &str| match name {
        "XDG_DATA_HOME" => Some(home.join(".local/share")),
        _ => None,
    };
    jdk_at(&d.join("usr/lib/jvm/java-17-openjdk"), "17.0.13", "Debian");
    jdk_at(&d.join("usr/lib/jvm/java-21-openjdk"), "21.0.5", "Debian");
    jdk_at(
        &home.join(".sdkman/candidates/java/21.0.2-tem"),
        "21.0.2",
        "Eclipse Adoptium",
    );
    jdk_at(
        &home.join(".sdkman/candidates/java/11.0.25-zulu"),
        "11.0.25",
        "Azul Systems, Inc.",
    );
    jdk_at(
        &home.join(".asdf/installs/java/temurin-17.0.12+7"),
        "17.0.12",
        "Eclipse Adoptium",
    );
    jdk_at(
        &home.join(".local/share/mise/installs/java/corretto-21.0.5.11.1"),
        "21.0.5.0.1",
        "Amazon.com Inc.",
    );
    jdk_at(
        &home.join(".jdks/openjdk-25"),
        "25.0.1",
        "Oracle Corporation",
    );
    jdk_at(
        &home.join(".gradle/jdks/eclipse_adoptium-11-amd64-linux"),
        "11.0.24",
        "Eclipse Adoptium",
    );
    let mut parents = own_folders(&var, Some(&home));
    parents.push(Parent::new("/usr/lib/jvm", d.join("usr/lib/jvm")));
    #[cfg(unix)]
    {
        // SDKMAN's default and a distribution's alias: links, found once.
        std::os::unix::fs::symlink("21.0.2-tem", home.join(".sdkman/candidates/java/current"))
            .unwrap();
        std::os::unix::fs::symlink("java-21-openjdk", d.join("usr/lib/jvm/default-java")).unwrap();
    }
    Machine {
        env: Env {
            parents,
            ..Env::default()
        },
        _dir: dir,
        d,
    }
}

#[test]
fn jdks_are_found_in_every_place_they_are_kept() {
    let m = machine();
    let root = m.d.join("work");
    std::fs::create_dir_all(&root).unwrap();
    let found = discover_in(&root, &m.env);
    let sources: Vec<(&str, &str)> = found
        .toolchains
        .iter()
        .map(|t| (t.source.as_str(), t.version.as_deref().unwrap()))
        .collect();
    assert_eq!(
        sources,
        [
            ("SDKMAN", "21.0.2"),
            ("SDKMAN", "11.0.25"),
            ("asdf", "17.0.12"),
            ("mise", "21.0.5.0.1"),
            ("~/.jdks", "25.0.1"),
            ("Gradle", "11.0.24"),
            ("/usr/lib/jvm", "21.0.5"),
            ("/usr/lib/jvm", "17.0.13"),
        ]
    );
    // Nothing on PATH or in JAVA_HOME: SDKMAN's default where it has one.
    #[cfg(unix)]
    {
        assert_eq!(found.reason.as_deref(), Some("SDKMAN default"));
        assert_eq!(
            found.detected.as_deref(),
            Some(found.toolchains[0].key.as_str())
        );
    }

    // JAVA_HOME first, then PATH's `java` (a link into a home), each once.
    let jvm = m.d.join("usr/lib/jvm");
    let mut env = m.env.clone();
    env.java_home = Some(jvm.join("java-17-openjdk"));
    let bin = m.d.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(jvm.join("java-21-openjdk/bin/java"), bin.join("java")).unwrap();
    env.path = path_of(&[&bin]);
    let found = discover_in(&root, &env);
    assert_eq!(found.toolchains[0].source, "JAVA_HOME");
    assert_eq!(found.reason.as_deref(), Some("JAVA_HOME"));
    assert_eq!(
        found.detected,
        Some(canonical(&jvm.join("java-17-openjdk")))
    );
    #[cfg(unix)]
    {
        assert_eq!(found.toolchains[1].source, "PATH");
        assert_eq!(
            found.toolchains[1].key,
            canonical(&jvm.join("java-21-openjdk"))
        );
        assert_eq!(found.toolchains.len(), 8, "each home once");
        env.java_home = None;
        let found = discover_in(&root, &env);
        assert_eq!(found.reason.as_deref(), Some("PATH"));
    }

    // A version manager's shim on PATH is no home's, and is passed over.
    let shims = m.d.join("home/.asdf/shims");
    std::fs::create_dir_all(&shims).unwrap();
    std::fs::write(shims.join(exe("java")), "#!/bin/sh\n").unwrap();
    let env = Env {
        path: path_of(&[&shims]),
        ..m.env.clone()
    };
    assert!(!discover_in(&root, &env)
        .toolchains
        .iter()
        .any(|t| t.source == "PATH"));
}

/// macOS' and Windows' layouts, as the code lists them.
#[test]
fn the_usual_folders_of_each_platform() {
    let home = Path::new("/Users/u");
    let none = |_: &str| None;
    let dirs = |os: Os, var: &dyn Fn(&str) -> Option<PathBuf>| -> Vec<PathBuf> {
        usual_folders(os, var, Some(home))
            .into_iter()
            .map(|p| p.dir)
            .collect()
    };
    let mac = dirs(Os::Mac, &none);
    assert!(mac.contains(&PathBuf::from("/Library/Java/JavaVirtualMachines")));
    assert!(mac.contains(&home.join("Library/Java/JavaVirtualMachines")));
    assert!(mac.contains(&PathBuf::from("/opt/homebrew/opt")));
    let brew = usual_folders(Os::Mac, &none, Some(home))
        .into_iter()
        .find(|p| p.source == "Homebrew")
        .unwrap();
    assert_eq!(brew.prefix, Some("openjdk"));
    assert!(dirs(Os::Linux, &none).contains(&PathBuf::from("/usr/lib/jvm")));
    let pf = PathBuf::from("C:/Program Files");
    let windows = dirs(Os::Windows, &|name: &str| {
        (name == "ProgramFiles" || name == "ProgramW6432").then(|| pf.clone())
    });
    assert_eq!(windows[0], pf.join("Java"));
    assert!(windows.contains(&pf.join("Eclipse Adoptium")));
    assert!(windows.contains(&pf.join("Microsoft")));
    assert_eq!(
        windows.len(),
        8,
        "the two variables naming one folder read it once"
    );
    // A Mac's `JavaVirtualMachines` as discovery reads it, and Homebrew's
    // `opt` only for its `openjdk` kegs.
    let dir = tempfile::tempdir().unwrap();
    let d = real_path(dir.path()).unwrap();
    jdk_at(
        &d.join("JavaVirtualMachines/zulu-21.jdk/Contents/Home"),
        "21.0.5",
        "Azul Systems, Inc.",
    );
    jdk_at(
        &d.join("opt/openjdk@17/libexec/openjdk.jdk/Contents/Home"),
        "17.0.13",
        "Homebrew",
    );
    jdk_at(&d.join("opt/other"), "11.0.1", "Not a keg");
    let env = Env {
        parents: vec![
            Parent::new(
                "/Library/Java/JavaVirtualMachines",
                d.join("JavaVirtualMachines"),
            ),
            Parent {
                prefix: Some("openjdk"),
                ..Parent::new("Homebrew", d.join("opt"))
            },
        ],
        ..Env::default()
    };
    let found = discover_in(&d, &env);
    let versions: Vec<&str> = found
        .toolchains
        .iter()
        .map(|t| t.version.as_deref().unwrap())
        .collect();
    assert_eq!(versions, ["21.0.5", "17.0.13"]);
    assert_eq!(found.toolchains[0].tag.as_deref(), Some("Azul Systems"));
}

#[test]
fn the_pins_files_are_read_as_text() {
    let named = |manager, name: &str| Want::Named {
        manager,
        name: name.into(),
        version: pin::version_in_name(name),
    };
    assert_eq!(
        pin::in_sdkmanrc("# comment\njava=21.0.2-tem\ngradle=8.14\n"),
        Some(named(Manager::Sdkman, "21.0.2-tem"))
    );
    assert_eq!(pin::in_sdkmanrc("gradle=8.14\n"), None);
    assert_eq!(
        pin::in_tool_versions("nodejs 22.1.0\njava temurin-21.0.2+13.0.LTS zulu-21 # x\n"),
        Some(named(Manager::Asdf, "temurin-21.0.2+13.0.LTS"))
    );
    assert_eq!(pin::in_tool_versions("java system\n"), None);
    assert_eq!(
        pin::in_java_version("\n17\n"),
        Some(named(Manager::Jenv, "17"))
    );
    let gradle = "plugins { id 'java' }\njava {\n    toolchain {\n        languageVersion = JavaLanguageVersion.of(17)\n    }\n}\n";
    assert_eq!(pin::in_gradle(gradle), Some(Want::Feature(17)));
    assert_eq!(
        pin::in_gradle(
            "java { toolchain { languageVersion.set(JavaLanguageVersion.of(\"21\")) } }"
        ),
        Some(Want::Feature(21))
    );
    assert_eq!(
        pin::in_gradle("kotlin {\n    jvmToolchain(11)\n}\n"),
        Some(Want::Feature(11))
    );
    assert_eq!(
        pin::in_gradle("// jvmToolchain(8)\nplugins { java }\n"),
        None
    );
    let pom = "<project><properties>\n<java.version>17</java.version>\n<maven.compiler.release>${java.version}</maven.compiler.release>\n</properties></project>";
    assert_eq!(pin::in_pom(pom), Some(Want::AtLeast(17)));
    assert_eq!(
        pin::in_pom("<maven.compiler.release>21</maven.compiler.release>"),
        Some(Want::AtLeast(21))
    );
    assert_eq!(
        pin::in_pom("<maven.compiler.source>8</maven.compiler.source>"),
        None
    );
    assert_eq!(Want::AtLeast(17).to_string(), "17 or later");
    assert_eq!(Want::Feature(21).to_string(), "21");

    // The nearest folder's version manager's file first, then the root's
    // build file.
    let dir = tempfile::tempdir().unwrap();
    let up = dir.path();
    let root = up.join("project");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("pom.xml"), pom).unwrap();
    let pin = pinned(&root).unwrap();
    assert_eq!(
        (pin.want, pin.file.as_str()),
        (Want::AtLeast(17), "pom.xml")
    );
    std::fs::write(root.join("build.gradle.kts"), "kotlin { jvmToolchain(21) }").unwrap();
    assert_eq!(pinned(&root).unwrap().file, "build.gradle.kts");
    std::fs::write(up.join(".tool-versions"), "java temurin-17.0.12+7\n").unwrap();
    assert_eq!(pinned(&root).unwrap().file, ".tool-versions");
    std::fs::write(root.join(".java-version"), "21\n").unwrap();
    std::fs::write(root.join(".sdkmanrc"), "java=21.0.2-tem\n").unwrap();
    let pin = pinned(&root).unwrap();
    assert_eq!(pin.file, ".sdkmanrc");
    assert_eq!(pin.want, named(Manager::Sdkman, "21.0.2-tem"));
}

#[test]
fn the_pin_picks_its_jdk_and_says_what_is_missing() {
    let m = machine();
    let root = m.d.join("work");
    std::fs::create_dir_all(&root).unwrap();
    let pin = |file: &str, text: &str| {
        for f in [
            ".sdkmanrc",
            ".tool-versions",
            ".java-version",
            "build.gradle",
            "pom.xml",
        ] {
            let _ = std::fs::remove_file(root.join(f));
        }
        std::fs::write(root.join(file), text).unwrap();
        let found = discover_in(&root, &m.env);
        let detected = found.detected.as_deref().and_then(|k| found.find(k));
        (
            detected.map(|t| t.source.clone()),
            detected.and_then(|t| t.version.clone()),
            found.reason.clone(),
            found.missing.clone(),
        )
    };
    let s = |t: &str| Some(t.to_string());
    // A manager's own name: its install of that name.
    assert_eq!(
        pin(".sdkmanrc", "java=11.0.25-zulu\n"),
        (s("SDKMAN"), s("11.0.25"), s(".sdkmanrc"), None)
    );
    assert_eq!(
        pin(".tool-versions", "java temurin-17.0.12+7\n"),
        (s("asdf"), s("17.0.12"), s(".tool-versions"), None)
    );
    assert_eq!(
        pin(".tool-versions", "java corretto-21.0.5.11.1\n"),
        (s("mise"), s("21.0.5.0.1"), s(".tool-versions"), None)
    );
    // A version: the newest JDK of it.
    assert_eq!(
        pin(".java-version", "17\n"),
        (s("/usr/lib/jvm"), s("17.0.13"), s(".java-version"), None)
    );
    // Gradle's toolchain: that release exactly; Maven's: it or later, the
    // default where it meets it, else the lowest release that does.
    assert_eq!(
        pin(
            "build.gradle",
            "java { toolchain { languageVersion = JavaLanguageVersion.of(11) } }"
        ),
        (s("SDKMAN"), s("11.0.25"), s("build.gradle"), None)
    );
    #[cfg(unix)]
    assert_eq!(
        pin(
            "pom.xml",
            "<maven.compiler.release>12</maven.compiler.release>"
        ),
        (s("SDKMAN"), s("21.0.2"), s("pom.xml"), None)
    );
    assert_eq!(
        pin(
            "pom.xml",
            "<maven.compiler.release>22</maven.compiler.release>"
        ),
        (s("~/.jdks"), s("25.0.1"), s("pom.xml"), None)
    );
    // Nothing meets it: the default runs, and the pin is said missing.
    let (_, _, reason, missing) = pin(".sdkmanrc", "java=22.0.1-tem\n");
    assert_eq!((reason, missing), (s(".sdkmanrc"), s("22.0.1-tem")));
    let (_, _, _, missing) = pin("build.gradle", "kotlin { jvmToolchain(23) }");
    assert_eq!(missing, s("23"));
    let (_, _, _, missing) = pin(
        "pom.xml",
        "<maven.compiler.release>26</maven.compiler.release>",
    );
    assert_eq!(missing, s("26 or later"));
    // The install lines, never run.
    assert_eq!(
        install_on(Os::Linux, "22.0.1-tem"),
        "sdk install java 22.0.1-tem"
    );
    assert_eq!(
        install_on(Os::Linux, "temurin-22.0.1+8"),
        "asdf install java temurin-22.0.1+8 (or mise install java@temurin-22.0.1+8)"
    );
    assert_eq!(
        install_on(Os::Linux, "26 or later"),
        "sudo apt install openjdk-26-jdk (or your system's JDK 26 package)"
    );
    assert_eq!(install_on(Os::Mac, "23"), "brew install openjdk@23");
    assert_eq!(
        install_on(Os::Windows, "17"),
        "winget install EclipseAdoptium.Temurin.17.JDK"
    );
}

/// The chosen JDK in a Java server's settings, Gradle's home for a project
/// with no wrapper, and the server's own JVM where the chosen one is too
/// old to run it.
#[test]
fn a_java_server_is_told_the_chosen_jdk() {
    let dir = tempfile::tempdir().unwrap();
    let d = real_path(dir.path()).unwrap();
    jdk_at(&d.join("jdk-17"), "17.0.13", "Eclipse Adoptium");
    jdk_at(&d.join("jdk-21"), "21.0.5", "Eclipse Adoptium");
    jdk_at(&d.join("jdk-8"), "1.8.0_392", "Eclipse Adoptium");
    let jdk17 = from_folder(&d.join("jdk-17")).unwrap();
    let jdk8 = from_folder(&d.join("jdk-8")).unwrap();
    let jdk21 = from_folder(&d.join("jdk-21")).unwrap();
    let root = d.join("project");
    std::fs::create_dir_all(&root).unwrap();
    let values = server::settings_for(Some(&jdk17), &root, None);
    assert_eq!(
        values,
        vec![
            (
                "/configuration/runtimes".to_string(),
                serde_json::json!([{"name": "JavaSE-17", "path": jdk17.key, "default": true}])
            ),
            (
                "/import/gradle/java/home".to_string(),
                serde_json::json!(jdk17.key)
            ),
        ]
    );
    assert_eq!(server::execution_environment(8), "JavaSE-1.8");
    assert_eq!(
        server::settings_for(Some(&jdk8), &root, None)[0].1[0]["name"],
        "JavaSE-1.8"
    );
    assert!(server::settings_for(None, &root, None).is_empty());

    // Gradle's home: the `gradle` on PATH's distribution (nixpkgs keeps it
    // under `libexec/gradle`), for a Gradle project with no wrapper.
    let dist = d.join("store/gradle-8.14.4");
    std::fs::create_dir_all(dist.join("bin")).unwrap();
    std::fs::create_dir_all(dist.join("libexec/gradle/lib")).unwrap();
    std::fs::write(dist.join("bin").join(exe("gradle")), "").unwrap();
    std::fs::write(
        dist.join("libexec/gradle/lib/gradle-launcher-8.14.4.jar"),
        "",
    )
    .unwrap();
    let path = path_of(&[&dist.join("bin")]);
    assert_eq!(
        server::gradle_home_in(&root, None, path.as_deref()),
        None,
        "no build file"
    );
    std::fs::write(root.join("build.gradle"), "plugins { id 'java' }\n").unwrap();
    assert_eq!(
        server::gradle_home_in(&root, None, path.as_deref()),
        Some(dist.join("libexec/gradle"))
    );
    // `GRADLE_HOME` goes before it where it names a distribution.
    let named = d.join("named");
    assert_eq!(
        server::gradle_home_in(&root, Some(named.clone()), path.as_deref()),
        Some(dist.join("libexec/gradle"))
    );
    std::fs::create_dir_all(named.join("lib")).unwrap();
    std::fs::write(named.join("lib/gradle-launcher-9.0.jar"), "").unwrap();
    assert_eq!(
        server::gradle_home_in(&root, Some(named.clone()), path.as_deref()),
        Some(named)
    );
    let values = server::settings_for(None, &root, path.as_deref());
    assert_eq!(values[0].0, "/import/gradle/home");
    std::fs::create_dir_all(root.join("gradle/wrapper")).unwrap();
    std::fs::write(root.join("gradle/wrapper/gradle-wrapper.properties"), "").unwrap();
    assert_eq!(
        server::gradle_home_in(&root, None, path.as_deref()),
        None,
        "the wrapper's"
    );

    // The server's JVM: the newest found that runs it, under a JDK older
    // than 21 or none; nothing under one that runs it.
    let all = [jdk8.clone(), jdk17.clone(), jdk21.clone()];
    assert_eq!(
        server::server_home(Some(&jdk17), &all),
        Some(PathBuf::from(&jdk21.key))
    );
    assert_eq!(server::server_home(Some(&jdk21), &all), None);
    assert_eq!(
        server::server_home(Some(&jdk8), &all[..2]),
        None,
        "none runs it"
    );
    assert_eq!(
        server::server_home(None, &all),
        Some(PathBuf::from(&jdk21.key))
    );
    // Chosen: told as before, and moved onto 21 where it is older.
    assert_eq!(
        server::server_jdk(Some(&jdk17), &all, false),
        server::ServerJdk {
            told: Some(jdk17.clone()),
            home: Some(PathBuf::from(&jdk21.key)),
        }
    );

    // Through the resolver: the JDK chosen for the folder.
    crate::activate(&root, "jdk", Some(jdk17.clone()));
    let values = crate::settings_of("jdk", &root.join("src"));
    assert_eq!(values[0].1[0]["path"], serde_json::json!(jdk17.key));
    assert!(crate::settings_of("go", &root).is_empty());
    let r = crate::resolve_with::<&str>(Path::new("java"), &[], std::slice::from_ref(&jdk17), None);
    assert_eq!(
        r.program,
        PathBuf::from(&jdk17.key).join("bin").join(exe("java"))
    );
    assert!(r
        .env
        .contains(&("JAVA_HOME".into(), jdk17.key.clone().into())));
    // Nothing chosen: the chosen JDK is no longer told; a runtime is told
    // only where this machine's own `java` cannot run the server, and then
    // it is that `java`'s JDK (`with_no_jdk_chosen_a_java_server_finds_its_own`).
    crate::deactivate(&root);
    let found = discover(&root);
    let java_home_set = std::env::var_os("JAVA_HOME").is_some_and(|v| !v.is_empty());
    let own = server::environment_jdk(&found.toolchains, java_home_set);
    for (pointer, value) in crate::settings_of("jdk", &root) {
        if pointer == "/configuration/runtimes" {
            assert_ne!(value[0]["path"], serde_json::json!(jdk17.key));
            assert_eq!(
                Some(&value[0]["path"]),
                own.map(|t| serde_json::json!(t.key)).as_ref()
            );
        }
    }
}

/// macOS' `/usr/bin/java` is Apple's launcher: `PATH`'s JDK is the newest
/// of the `JavaVirtualMachines` folders, which it runs, and with none there
/// it is no JDK: nothing found, nothing to probe (it is never started).
#[test]
fn apples_java_is_the_jdk_it_launches() {
    let dir = tempfile::tempdir().unwrap();
    let d = real_path(dir.path()).unwrap();
    let bin = d.join("usr/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let java = bin.join(exe("java"));
    std::fs::write(&java, "").unwrap();
    let home = d.join("Users/u");
    let mut parents = vec![Parent::new("system", d.join(JAVA_VIRTUAL_MACHINES))];
    parents.push(Parent::new("user", home.join(JAVA_VIRTUAL_MACHINES)));
    parents.push(Parent {
        prefix: Some("openjdk"),
        ..Parent::new("Homebrew", d.join("opt"))
    });
    let env = Env {
        path: path_of(&[&bin]),
        parents,
        apple_java: Some(java.clone()),
        ..Env::default()
    };
    // No JDK: no toolchain, by discovery, by its path or by its folder.
    let found = discover_in(&d, &env);
    assert!(found.toolchains.is_empty(), "{:?}", found.toolchains);
    assert_eq!(found.detected, None);
    assert_eq!(from_folder(&java), None);
    assert_eq!(from_folder(&d.join("usr")), None);
    // Homebrew's alone: found, but not what the launcher runs.
    let brew = d.join("opt/openjdk/libexec/openjdk.jdk/Contents/Home");
    jdk_at(&brew, "26.0.1", "Homebrew");
    let found = discover_in(&d, &env);
    assert_eq!(found.reason.as_deref(), Some("newest found"));
    assert!(server::environment_jdk(&found.toolchains, false).is_none());
    // The newest of the system's folder and the user's, whatever Homebrew
    // has: a shell's `java`, which the server is told of where it moves.
    let system = d.join(JAVA_VIRTUAL_MACHINES);
    let at = |parent: &Path, name: &str| parent.join(name).join("Contents/Home");
    jdk_at(
        &at(&system, "temurin-11.jdk"),
        "11.0.25",
        "Eclipse Adoptium",
    );
    let user = home.join(JAVA_VIRTUAL_MACHINES);
    jdk_at(&at(&user, "corretto-17.jdk"), "17.0.13", "Amazon.com Inc.");
    let found = discover_in(&d, &env);
    let corretto = canonical(&at(&user, "corretto-17.jdk"));
    assert_eq!(found.reason.as_deref(), Some("PATH"));
    assert_eq!(found.detected.as_deref(), Some(corretto.as_str()));
    assert_eq!(found.toolchains.len(), 3, "each home once");
    let jdk = server::server_jdk(None, &found.toolchains, false);
    assert_eq!(jdk.told.map(|t| t.key), Some(corretto));
    assert_eq!(jdk.home, Some(PathBuf::from(canonical(&brew))));
}

/// Homebrew's layout: `opt/openjdk@21` and `opt/openjdk` are links to one
/// keg in the `Cellar`, whose `bin/java` is a link into its `libexec`'s
/// bundle; a `java` of the prefix's `bin` leads there too.
#[cfg(unix)]
#[test]
fn homebrews_kegs_are_found_once_through_their_links() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let d = real_path(dir.path()).unwrap();
    let keg = d.join("Cellar/openjdk@21/21.0.5");
    let home = keg.join("libexec/openjdk.jdk/Contents/Home");
    jdk_at(&home, "21.0.5", "Homebrew");
    for folder in ["opt", "bin", "Cellar/openjdk@21/21.0.5/bin"] {
        std::fs::create_dir_all(d.join(folder)).unwrap();
    }
    symlink(
        "../libexec/openjdk.jdk/Contents/Home/bin/java",
        keg.join("bin/java"),
    )
    .unwrap();
    for name in ["openjdk", "openjdk@21"] {
        symlink("../Cellar/openjdk@21/21.0.5", d.join("opt").join(name)).unwrap();
    }
    symlink("../opt/openjdk@21/bin/java", d.join("bin/java")).unwrap();
    let mut env = Env {
        parents: vec![Parent {
            prefix: Some("openjdk"),
            ..Parent::new("Homebrew", d.join("opt"))
        }],
        ..Env::default()
    };
    let found = discover_in(&d, &env);
    assert_eq!(found.toolchains.len(), 1, "one keg");
    assert_eq!(found.toolchains[0].key, home.display().to_string());
    assert_eq!(found.toolchains[0].source, "Homebrew");
    env.path = path_of(&[&d.join("bin")]);
    let found = discover_in(&d, &env);
    assert_eq!(found.toolchains[0].source, "PATH");
    for named in ["opt/openjdk@21", "opt/openjdk/bin/java", "bin/java"] {
        let t = from_folder(&d.join(named)).expect(named);
        assert_eq!(t.key, home.display().to_string(), "{named}");
    }
}

/// This Mac's `/usr/libexec/java_home` against the list (it prints and
/// opens nothing, with a JDK or none): the JDK it answers is found, and is
/// the one `/usr/bin/java` alone on `PATH` means; where it answers none
/// neither does `/usr/bin/java`.
#[cfg(target_os = "macos")]
#[test]
fn java_homes_answer_is_the_jdk_of_apples_java() {
    let out = std::process::Command::new("/usr/libexec/java_home")
        .env_remove("JAVA_HOME")
        .env_remove("JAVA_VERSION")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let answer = (out.status.success() && !said.is_empty())
        .then(|| from_folder(Path::new(&said)).expect("a home"));
    eprintln!("java_home: {:?}", answer.as_ref().map(|t| &t.key));
    let env = Env {
        path: Some("/usr/bin".into()),
        java_home: None,
        ..Env::from_process()
    };
    let dir = tempfile::tempdir().unwrap();
    let found = discover_in(dir.path(), &env);
    for t in &found.toolchains {
        eprintln!("{} {}: {}", t.source, t.name, t.key);
    }
    let on_path = found.toolchains.iter().find(|t| t.source == "PATH");
    assert_eq!(on_path.map(|t| &t.key), answer.as_ref().map(|t| &t.key));
}

/// The owner's decision of 2026-12-22 (`docs/java.md` point 10): with
/// nothing chosen a Java server is told no JDK and runs on the
/// environment's (`JAVA_HOME`'s, else `PATH`'s), as .NET's servers keep the
/// `dotnet` on `PATH`; only where that one cannot run it is it moved onto
/// the newest that can, and the environment's JDK told as its runtime.
#[test]
fn with_no_jdk_chosen_a_java_server_finds_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let d = real_path(dir.path()).unwrap();
    jdk_at(&d.join("jdk-17"), "17.0.13", "Eclipse Adoptium");
    jdk_at(&d.join("jdk-21"), "21.0.5", "Eclipse Adoptium");
    jdk_at(&d.join("jdk-25"), "25.0.1", "Eclipse Adoptium");
    let tagged = |name: &str, source: &str| {
        let mut t = from_folder(&d.join(name)).unwrap();
        t.source = source.to_string();
        t
    };
    let none = server::ServerJdk::default();
    // `PATH`'s 21 runs it: nothing told, nothing moved, even with a newer
    // JDK and an older one found.
    let found = [
        tagged("jdk-21", "PATH"),
        tagged("jdk-25", "~/.jdks"),
        tagged("jdk-17", "SDKMAN"),
    ];
    assert_eq!(server::server_jdk(None, &found, false), none);
    // `JAVA_HOME`'s 17 is what a shell's `java` is: the server moves onto
    // 25, the newest, and is told 17 as the project's runtime.
    let found = [
        tagged("jdk-17", "JAVA_HOME"),
        tagged("jdk-21", "PATH"),
        tagged("jdk-25", "~/.jdks"),
    ];
    let jdk = server::server_jdk(None, &found, true);
    assert_eq!(
        jdk.told.as_ref().map(|t| t.key.as_str()),
        Some(found[0].key.as_str())
    );
    assert_eq!(jdk.home, Some(PathBuf::from(&found[2].key)));
    let values = server::settings_for(jdk.told.as_ref(), &d, None);
    assert_eq!(values[0].1[0]["name"], "JavaSE-17");
    // A `JAVA_HOME` that names no home: the server moves, nothing told.
    let found = [tagged("jdk-21", "PATH")];
    assert_eq!(
        server::server_jdk(None, &found, true),
        server::ServerJdk {
            told: None,
            home: Some(PathBuf::from(&found[0].key)),
        }
    );
    // No `java` at all in the environment: the server still starts on one
    // found; nothing runs it: nothing given.
    let found = [tagged("jdk-21", "~/.jdks"), tagged("jdk-17", "SDKMAN")];
    assert_eq!(
        server::server_jdk(None, &found, false).home,
        Some(PathBuf::from(&found[0].key))
    );
    assert_eq!(server::server_jdk(None, &found[1..], false), none);
}

/// The kind as the table lists it, and the terminal's key.
#[test]
fn the_kind_is_the_jdk() {
    let kind = crate::kind("jdk").unwrap();
    assert!(kind.owns("src/Main.java") && kind.owns("App.kt"));
    assert!(!kind.owns("build.gradle.kts") && !kind.owns("pom.xml"));
    assert_eq!(kind.list_key, Some("java.runtimes"));
    assert_eq!(kind.terminal_key, Some("java.terminal.addJavaToolchain"));
    // As the .NET SDK's: shown, never applied unchosen (`docs/java.md`
    // point 10).
    assert!(!kind.follows_pin);
    assert_eq!(kind.follows_pin, crate::kind("dotnet").unwrap().follows_pin);
    let t = Toolchain {
        kind: "jdk",
        key: "/j".into(),
        path: vec![PathBuf::from("/j/bin")],
        env: vec![("JAVA_HOME".into(), "/j".into())],
        ..Toolchain::default()
    };
    let env = crate::terminal_env(&[t], |_| true, path_of(&[Path::new("/usr/bin")]));
    assert_eq!(env[0], ("JAVA_HOME".to_string(), "/j".to_string()));
    assert!(env[1].1.starts_with("/j/bin"));
}

/// A real JDK 21 (or later): `WEEP_TEST_JDK` names its home, else the
/// `java` on `PATH`'s. Its `release` file and its `java -version` agree,
/// and discovery finds it with no process. Skipped without one.
#[test]
fn a_real_jdk_is_found_and_its_files_agree_with_its_java() {
    let home = std::env::var_os("WEEP_TEST_JDK")
        .map(PathBuf::from)
        .or_else(|| {
            crate::find_on("java", std::env::var_os("PATH").as_deref())
                .and_then(|j| home_of_program(&j))
        });
    let Some(home) = home else {
        eprintln!("skipped: no JDK (WEEP_TEST_JDK, or a java on PATH)");
        return;
    };
    let t = from_folder(&home).expect("a home");
    let release = t.version.clone().expect("its release file's version");
    let probed = version_of_program(t.tool("java").unwrap()).expect("java -version");
    eprintln!("{}: release {release}, java -version {probed}", t.key);
    assert_eq!(v(&release).major(), v(&probed).major());
    assert!(v(&release).starts_with(&v(&probed)) || v(&probed).starts_with(&v(&release)));
    let env = Env {
        java_home: Some(home.clone()),
        ..Env::default()
    };
    let found = discover_in(&home, &env);
    assert_eq!(found.detected.as_deref(), Some(t.key.as_str()));
    // The probe leaves a version its files gave alone, and runs nothing.
    let mut probed_found = found.clone();
    probe(&home, &mut probed_found);
    assert_eq!(probed_found.toolchains[0].version, t.version);
}

/// Windows' layout as discovery reads it (`docs/platform-checks.md`, "Java
/// and Kotlin", Windows item 1): the vendors' folders under `Program
/// Files` (Oracle's `Java`, Adoptium's, Microsoft's), IntelliJ's
/// `%USERPROFILE%\.jdks`, `JAVA_HOME` and `PATH`'s `java.exe`, each home
/// once, named as the tools write it (no `\\?\`); a `java.runtimes` entry
/// by its home, its `bin` or its `java.exe`.
#[cfg(windows)]
#[test]
fn windows_jdks_are_found_in_their_usual_folders() {
    let dir = tempfile::tempdir().unwrap();
    let d = real_path(dir.path()).unwrap();
    let pf = d.join("Program Files");
    let profile = d.join("Users").join("a b");
    let oracle = pf.join(r"Java\jdk-17");
    let temurin = pf.join(r"Eclipse Adoptium\jdk-21.0.12.101-hotspot");
    let microsoft = pf.join(r"Microsoft\jdk-21.0.6.7-hotspot");
    let jetbrains = profile.join(r".jdks\openjdk-25");
    jdk_at(&oracle, "17.0.12", "Oracle Corporation");
    jdk_at(&temurin, "21.0.12", "Eclipse Adoptium");
    jdk_at(&microsoft, "21.0.6", "Microsoft");
    jdk_at(&jetbrains, "25.0.1", "Oracle Corporation");
    let var = |name: &str| match name {
        "ProgramFiles" | "ProgramW6432" => Some(pf.clone()),
        _ => None,
    };
    let mut parents = own_folders(&var, Some(&profile));
    parents.extend(usual_folders(Os::Windows, &var, Some(&profile)));
    let env = Env {
        // The installer's `bin` on `PATH`, as Adoptium's MSI puts it.
        path: path_of(&[&temurin.join("bin")]),
        java_home: Some(microsoft.clone()),
        parents,
        ..Env::default()
    };
    let root = d.join("work");
    std::fs::create_dir_all(&root).unwrap();
    let found = discover_in(&root, &env);
    let sources: Vec<(String, &str)> = found
        .toolchains
        .iter()
        .map(|t| (t.source.clone(), t.version.as_deref().unwrap()))
        .collect();
    let named = |p: &Path| p.display().to_string();
    assert_eq!(
        sources,
        [
            ("JAVA_HOME".to_string(), "21.0.6"),
            ("PATH".to_string(), "21.0.12"),
            ("~/.jdks".to_string(), "25.0.1"),
            (named(&pf.join("Java")), "17.0.12"),
        ],
        "each home once"
    );
    assert_eq!(found.reason.as_deref(), Some("JAVA_HOME"));
    assert_eq!(found.detected, Some(named(&microsoft)));
    for t in &found.toolchains {
        assert!(!t.key.starts_with(r"\\?\"), "{}", t.key);
        assert_eq!(t.env, vec![("JAVA_HOME".to_string(), t.key.clone())]);
        assert_eq!(
            t.tool("java"),
            Some(Path::new(&t.key).join(r"bin\java.exe").as_path())
        );
    }
    // IntelliJ's download named under the profile, as the selector shows it.
    let jdks = found
        .toolchains
        .iter()
        .find(|t| t.source == "~/.jdks")
        .unwrap();
    assert_eq!(jdks.key, named(&jetbrains));
    // A `java.runtimes` entry: the home, its `bin` or its `java.exe`.
    for entry in [
        temurin.clone(),
        temurin.join("bin"),
        temurin.join(r"bin\java.exe"),
    ] {
        let t = from_folder(&entry).unwrap();
        assert_eq!(t.key, named(&temurin), "{}", entry.display());
        assert_eq!(t.tag.as_deref(), Some("Eclipse Adoptium"));
    }
}
