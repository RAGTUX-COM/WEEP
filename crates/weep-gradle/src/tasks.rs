//! A Gradle build's tasks: **how they are listed without a daemon started
//! unasked** (decision 6, `docs/java.md`). Until the user clicks "Reload
//! project", the tree shows the tasks a build script's plugins bring, read
//! from its text ([`from_plugins`]; Gradle's own names, the common ones).
//! The click runs Gradle with WEEP's init script ([`INIT_SCRIPT`]): its
//! task `weepTasks` writes every project of the build (Gradle's own list,
//! with each one's folder) and every task with its group and description
//! into a file of WEEP's cache ([`listing_file`]), which the tree reads
//! from then on ([`read_listing`]), until a build script is newer than it.
//! The same script's `weepResolve` resolves every resolvable configuration
//! of every project: "Download dependencies".

use std::path::{Path, PathBuf};

/// WEEP's init script (Groovy, read by every Gradle from 6.1 on, whatever
/// the build's own scripts' language). It changes nothing of the build: it
/// adds two tasks, run only when named.
pub const INIT_SCRIPT: &str = r#"// WEEP's init script (weep-gradle): `weepTasks` writes the build's projects and
// tasks to the file the project property `weepOut` names; `weepResolve`
// resolves every resolvable configuration ("Download dependencies").
def weepOut = gradle.startParameter.projectProperties.get('weepOut')
gradle.rootProject { root ->
    root.tasks.register('weepTasks') {
        doLast {
            def lines = ['weep-gradle-tasks 1']
            root.allprojects.each { p ->
                lines << ['P', p.path, p.projectDir.absolutePath, p.name].join('\t')
                p.tasks.each { t ->
                    def d = (t.description ?: '').replaceAll('[\\t\\r\\n]+', ' ')
                    lines << ['T', p.path, t.name, t.group ?: '', d].join('\t')
                }
            }
            new File(weepOut).text = lines.join('\n') + '\n'
        }
    }
}
gradle.allprojects { p ->
    p.tasks.register('weepResolve') {
        doLast {
            p.configurations.findAll { it.canBeResolved }.each { c ->
                c.incoming.artifactView { lenient(true) }.files.files
            }
        }
    }
}
"#;

/// A task as listed or as a plugin brings it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub name: String,
    /// Gradle's group (`build`, `verification`); empty for none ("other").
    pub group: String,
    pub description: String,
}

/// A project as Gradle listed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// Its path (`:`, `:app`).
    pub path: String,
    pub dir: PathBuf,
    pub name: String,
    pub tasks: Vec<Task>,
}

/// The listing file's text read; `None` for another file.
pub fn read_listing(text: &str) -> Option<Vec<Listed>> {
    let mut lines = text.lines();
    if lines.next()? != "weep-gradle-tasks 1" {
        return None;
    }
    let mut out: Vec<Listed> = Vec::new();
    for line in lines {
        let f: Vec<&str> = line.split('\t').collect();
        match f.as_slice() {
            ["P", path, dir, name] => out.push(Listed {
                path: path.to_string(),
                dir: PathBuf::from(dir),
                name: name.to_string(),
                tasks: Vec::new(),
            }),
            ["T", path, name, group, rest @ ..] => {
                if let Some(p) = out.iter_mut().find(|p| p.path == *path) {
                    p.tasks.push(Task {
                        name: name.to_string(),
                        group: group.to_string(),
                        description: rest.join(" "),
                    });
                }
            }
            _ => {}
        }
    }
    Some(out)
}

/// FNV-1a, for a file name per build.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    })
}

/// The folder of WEEP's Gradle files under its cache folder.
pub fn folder(cache: &Path) -> PathBuf {
    cache.join("gradle")
}

/// The listing file of the build at `root`.
pub fn listing_file(cache: &Path, root: &Path) -> PathBuf {
    folder(cache).join(format!(
        "tasks-{:016x}.tsv",
        hash(&root.display().to_string())
    ))
}

/// The init script's file, written when missing or changed.
pub fn init_script(cache: &Path) -> std::io::Result<PathBuf> {
    let file = folder(cache).join("weep-init.gradle");
    if std::fs::read_to_string(&file).ok().as_deref() != Some(INIT_SCRIPT) {
        std::fs::create_dir_all(folder(cache))?;
        std::fs::write(&file, INIT_SCRIPT)?;
    }
    Ok(file)
}

/// The tasks a project's plugins bring, by Gradle's names and groups (the
/// common ones: Gradle lists many more once asked). A project with no
/// plugin WEEP knows gets the help tasks alone.
pub fn from_plugins(plugins: &[String]) -> Vec<Task> {
    let task = |name: &str, group: &str, description: &str| Task {
        name: name.into(),
        group: group.into(),
        description: description.into(),
    };
    let has = |ids: &[&str]| plugins.iter().any(|p| ids.contains(&p.as_str()));
    let jvm = has(&[
        "java",
        "java-library",
        "application",
        "groovy",
        "scala",
        "war",
        "java-gradle-plugin",
        "org.jetbrains.kotlin.jvm",
        "org.springframework.boot",
    ]);
    let mut out = Vec::new();
    if jvm || has(&["base"]) {
        out.push(task(
            "assemble",
            "build",
            "Assembles the outputs of this project.",
        ));
        out.push(task("build", "build", "Assembles and tests this project."));
        out.push(task("clean", "build", "Deletes the build directory."));
        out.push(task("check", "verification", "Runs all checks."));
    }
    if jvm {
        out.push(task("classes", "build", "Assembles main classes."));
        out.push(task(
            "jar",
            "build",
            "Assembles a jar archive containing the classes of the 'main' feature.",
        ));
        out.push(task(
            "javadoc",
            "documentation",
            "Generates Javadoc API documentation for the 'main' feature.",
        ));
        out.push(task("test", "verification", "Runs the test suite."));
    }
    if has(&["application"]) {
        out.push(task(
            "run",
            "application",
            "Runs this project as a JVM application",
        ));
        out.push(task(
            "installDist",
            "distribution",
            "Installs the project as a distribution as-is.",
        ));
        out.push(task(
            "distZip",
            "distribution",
            "Bundles the project as a distribution.",
        ));
    }
    if has(&["org.springframework.boot"]) {
        out.push(task(
            "bootRun",
            "application",
            "Runs this project as a Spring Boot application.",
        ));
    }
    out.push(task(
        "dependencies",
        "help",
        "Displays all dependencies declared in this project.",
    ));
    out.push(task(
        "tasks",
        "help",
        "Displays the tasks runnable from this project.",
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listing_reads() {
        let text = "weep-gradle-tasks 1\nP\t:\t/w\tshop\nT\t:\tbuild\tbuild\tAssembles and tests.\nP\t:app\t/w/app\tapp\nT\t:app\trun\tapplication\tRuns it\nT\t:app\tcompileJava\t\tCompiles.\n";
        let l = read_listing(text).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(
            (l[1].path.as_str(), l[1].dir.as_path()),
            (":app", Path::new("/w/app"))
        );
        assert_eq!(
            l[1].tasks[1],
            Task {
                name: "compileJava".into(),
                group: String::new(),
                description: "Compiles.".into()
            }
        );
        assert!(read_listing("other").is_none());
    }

    #[test]
    fn plugins_bring_their_tasks() {
        let names = |p: &[&str]| {
            from_plugins(&p.iter().map(|s| s.to_string()).collect::<Vec<_>>())
                .into_iter()
                .map(|t| t.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&[]), ["dependencies", "tasks"]);
        assert!(names(&["application"]).contains(&"run".to_string()));
        assert!(names(&["org.jetbrains.kotlin.jvm"]).contains(&"test".to_string()));
        let cache = tempfile::tempdir().unwrap();
        let f = init_script(cache.path()).unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), INIT_SCRIPT);
        let a = listing_file(cache.path(), Path::new("/w/a"));
        assert_ne!(a, listing_file(cache.path(), Path::new("/w/b")));
        assert!(a.starts_with(folder(cache.path())));
    }
}
