//! CMake's file API (`cmake-file-api(7)`): the query WEEP writes into a
//! build folder before it configures, and the reply CMake leaves there
//! after each generate step, read as the targets of each configuration
//! with their kinds, sources, artifacts and the line that declared them.
//!
//! The query is a client's own (`query/client-weep/query.json`), so it
//! never touches another client's (an IDE's) or the shared stateless
//! queries. The reply is read from the newest index's `objects`, whoever
//! asked: a folder another IDE configured with a codemodel query reads as
//! well as WEEP's own. Reading starts nothing.

use serde_json::Value;
use std::path::{Path, PathBuf};

/// The client's folder name under `query/` (`client-<name>`, as the file
/// API asks clients to name themselves).
pub const CLIENT: &str = "client-weep";

/// What WEEP asks CMake for: the code model (targets, sources,
/// artifacts) and the cache (the build type a single-configuration
/// generator was given).
pub const QUERY: &str =
    r#"{"requests":[{"kind":"codemodel","version":2},{"kind":"cache","version":2}]}"#;

/// `<build>/.cmake/api/v1`.
pub fn api_dir(build: &Path) -> PathBuf {
    build.join(".cmake").join("api").join("v1")
}

/// The query file WEEP writes.
pub fn query_file(build: &Path) -> PathBuf {
    api_dir(build).join("query").join(CLIENT).join("query.json")
}

/// Writes WEEP's query into the build folder (made if missing): the next
/// configure (WEEP's or the user's own) answers it. Unchanged if already
/// there.
pub fn write_query(build: &Path) -> std::io::Result<()> {
    let file = query_file(build);
    if std::fs::read_to_string(&file).is_ok_and(|t| t == QUERY) {
        return Ok(());
    }
    std::fs::create_dir_all(file.parent().unwrap_or(build))?;
    std::fs::write(&file, QUERY)
}

/// The newest reply index in a build folder: the largest name in
/// lexicographic order, as the file API says.
pub fn reply_index(build: &Path) -> Option<PathBuf> {
    let dir = api_dir(build).join("reply");
    std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("index-") && n.ends_with(".json"))
        .max()
        .map(|n| dir.join(n))
}

/// Whether the folder holds a reply with a code model: CMake configured
/// it with a codemodel query in place.
pub fn has_reply(build: &Path) -> bool {
    Reply::read(build).is_ok()
}

/// What a target is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Executable,
    StaticLibrary,
    SharedLibrary,
    ModuleLibrary,
    ObjectLibrary,
    InterfaceLibrary,
    /// `add_custom_target` and CMake's own (`ALL_BUILD`).
    Utility,
    Other(String),
}

impl TargetKind {
    fn parse(text: &str) -> TargetKind {
        match text {
            "EXECUTABLE" => TargetKind::Executable,
            "STATIC_LIBRARY" => TargetKind::StaticLibrary,
            "SHARED_LIBRARY" => TargetKind::SharedLibrary,
            "MODULE_LIBRARY" => TargetKind::ModuleLibrary,
            "OBJECT_LIBRARY" => TargetKind::ObjectLibrary,
            "INTERFACE_LIBRARY" => TargetKind::InterfaceLibrary,
            "UTILITY" => TargetKind::Utility,
            other => TargetKind::Other(other.to_string()),
        }
    }

    pub fn is_library(&self) -> bool {
        matches!(
            self,
            TargetKind::StaticLibrary
                | TargetKind::SharedLibrary
                | TargetKind::ModuleLibrary
                | TargetKind::ObjectLibrary
                | TargetKind::InterfaceLibrary
        )
    }
}

/// One target of one configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    /// The code model's id (`name::@hash`), what dependencies name.
    pub id: String,
    pub kind: TargetKind,
    /// What it builds, absolute (an executable's `.exe` on Windows is in
    /// the name CMake gives).
    pub artifacts: Vec<PathBuf>,
    /// Its source files, absolute.
    pub sources: Vec<PathBuf>,
    /// The source folder of the `CMakeLists.txt` that declared it.
    pub folder: PathBuf,
    /// The file and 1-based line of the command that declared it
    /// (`add_executable`), when CMake says.
    pub defined_at: Option<(PathBuf, usize)>,
    /// What it links (the link line's libraries) and the targets it
    /// depends on, by name: enough to tell a test framework's binary.
    pub links: Vec<String>,
    /// Its project, an index into [`Config::projects`].
    pub project: usize,
}

impl Target {
    /// The executable it builds, if it is one.
    pub fn executable(&self) -> Option<&Path> {
        (self.kind == TargetKind::Executable)
            .then(|| self.artifacts.first().map(PathBuf::as_path))
            .flatten()
    }

    /// Whether `file` is one of its sources (paths compared as given and
    /// as the disk resolves them).
    pub fn compiles(&self, file: &Path) -> bool {
        let canonical = file.canonicalize().ok();
        self.sources
            .iter()
            .any(|s| s == file || (canonical.is_some() && s.canonicalize().ok() == canonical))
    }

    /// The test framework the target's binary is of, by what it links.
    pub fn framework(&self) -> Option<Framework> {
        framework_of(self.links.iter().map(String::as_str))
    }
}

/// A test framework whose binaries the Tests tool reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Framework {
    GoogleTest,
    Catch2,
}

/// The framework a binary that links `links` (library paths, target
/// names, flags) is of: GoogleTest's `gtest`/`gmock` libraries, Catch2's
/// `Catch2` ones, in any spelling CMake gives them (an imported target's
/// file, a `FetchContent` target's name, `-lgtest`).
pub fn framework_of<'a>(links: impl IntoIterator<Item = &'a str>) -> Option<Framework> {
    let mut found = None;
    for link in links {
        let name = Path::new(link)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(link)
            .to_ascii_lowercase();
        let name = name.split("::").last().unwrap_or(&name).to_string();
        let name = name.trim_start_matches("-l").trim_start_matches("lib");
        if name.starts_with("gtest") || name.starts_with("gmock") {
            return Some(Framework::GoogleTest);
        }
        if name.starts_with("catch2") {
            found = Some(Framework::Catch2);
        }
    }
    found
}

/// A project of one configuration (`project()`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectInfo {
    pub name: String,
    /// Indexes into [`Config::targets`].
    pub targets: Vec<usize>,
}

/// One configuration (`Debug`, `Release`, ...; one for a
/// single-configuration generator, named by its build type, maybe empty).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub name: String,
    pub projects: Vec<ProjectInfo>,
    pub targets: Vec<Target>,
}

impl Config {
    pub fn target(&self, name: &str) -> Option<&Target> {
        self.targets.iter().find(|t| t.name == name)
    }

    /// The executable target that compiles `file`: the first by name.
    pub fn executable_of(&self, file: &Path) -> Option<&Target> {
        let mut found: Vec<&Target> = self
            .targets
            .iter()
            .filter(|t| t.kind == TargetKind::Executable && t.compiles(file))
            .collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        found.first().copied()
    }
}

/// A build folder's reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    /// The top source folder and the build folder, as CMake has them.
    pub source: PathBuf,
    pub build: PathBuf,
    /// The generator's name and whether it builds several configurations
    /// (Visual Studio, Xcode, Ninja Multi-Config).
    pub generator: String,
    pub multi_config: bool,
    /// The `cmake` and `ctest` programs that configured the folder.
    pub cmake: Option<PathBuf>,
    pub ctest: Option<PathBuf>,
    pub configs: Vec<Config>,
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn read_json(path: &Path) -> Result<Value, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// `path` against `base` unless absolute.
fn against(base: &Path, path: &str) -> PathBuf {
    let p = Path::new(path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p)
    }
}

impl Reply {
    /// The newest reply in `build`; an error says what is missing.
    pub fn read(build: &Path) -> Result<Reply, String> {
        let index = reply_index(build).ok_or_else(|| {
            format!(
                "{} has no reply of CMake's file API: it was not configured since WEEP's query was written",
                build.display()
            )
        })?;
        let index = read_json(&index)?;
        let reply_dir = api_dir(build).join("reply");
        let codemodel = index
            .get("objects")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|o| {
                text(o, "kind") == "codemodel"
                    && o.pointer("/version/major").and_then(Value::as_u64) == Some(2)
            })
            .map(|o| text(o, "jsonFile").to_string())
            .ok_or_else(|| format!("{}: the reply has no code model", build.display()))?;
        let model = read_json(&reply_dir.join(&codemodel))?;
        let generator = index.pointer("/cmake/generator");
        let program = |name: &str| {
            index
                .pointer(&format!("/cmake/paths/{name}"))
                .and_then(Value::as_str)
                .map(PathBuf::from)
        };
        let source = PathBuf::from(
            model
                .pointer("/paths/source")
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        let build_dir = model
            .pointer("/paths/build")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .unwrap_or_else(|| build.to_path_buf());
        let mut configs = Vec::new();
        for c in model
            .get("configurations")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            configs.push(read_config(c, &reply_dir, &source, &build_dir));
        }
        Ok(Reply {
            generator: generator
                .map(|g| text(g, "name").to_string())
                .unwrap_or_default(),
            multi_config: generator
                .and_then(|g| g.get("multiConfig"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            cmake: program("cmake"),
            ctest: program("ctest"),
            source,
            build: build_dir,
            configs,
        })
    }

    /// The configuration `name` (case ignored, as CMake's `--config`
    /// takes it), else the first: a single-configuration generator has
    /// one, whatever its build type.
    pub fn config(&self, name: Option<&str>) -> Option<&Config> {
        name.and_then(|n| self.configs.iter().find(|c| c.name.eq_ignore_ascii_case(n)))
            .or_else(|| self.configs.first())
    }
}

fn read_config(c: &Value, reply_dir: &Path, source: &Path, build: &Path) -> Config {
    let name = text(c, "name").to_string();
    let projects = c
        .get("projects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|p| ProjectInfo {
            name: text(p, "name").to_string(),
            targets: p
                .get("targetIndexes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|i| i.as_u64().map(|i| i as usize))
                .collect(),
        })
        .collect();
    let mut targets = Vec::new();
    let listed: Vec<&Value> = c
        .get("targets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    // Dependencies name targets by id.
    let names: Vec<(String, String)> = listed
        .iter()
        .map(|t| (text(t, "id").to_string(), text(t, "name").to_string()))
        .collect();
    for t in &listed {
        let project = t.get("projectIndex").and_then(Value::as_u64).unwrap_or(0) as usize;
        let detail = read_json(&reply_dir.join(text(t, "jsonFile"))).unwrap_or(Value::Null);
        targets.push(read_target(t, &detail, project, source, build, &names));
    }
    Config {
        name,
        projects,
        targets,
    }
}

fn read_target(
    listed: &Value,
    t: &Value,
    project: usize,
    source: &Path,
    build: &Path,
    names: &[(String, String)],
) -> Target {
    let list = |key: &str| -> Vec<&Value> {
        t.get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .collect()
    };
    let artifacts = list("artifacts")
        .into_iter()
        .map(|a| against(build, text(a, "path")))
        .collect();
    let sources = list("sources")
        .into_iter()
        .filter(|s| {
            !s.get("isGenerated")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .map(|s| against(source, text(s, "path")))
        .collect();
    let folder = against(
        source,
        t.pointer("/paths/source")
            .and_then(Value::as_str)
            .unwrap_or("."),
    );
    let defined_at = t.get("backtrace").and_then(Value::as_u64).and_then(|node| {
        let graph = t.get("backtraceGraph")?;
        let node = graph.get("nodes")?.get(node as usize)?;
        let file = graph
            .get("files")?
            .get(node.get("file")?.as_u64()? as usize)?
            .as_str()?;
        let line = node.get("line")?.as_u64()? as usize;
        Some((against(source, file), line))
    });
    let mut links: Vec<String> = t
        .pointer("/link/commandFragments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|f| text(f, "role") == "libraries")
        .map(|f| text(f, "fragment").to_string())
        .collect();
    for d in list("dependencies") {
        let id = text(d, "id");
        let name = names
            .iter()
            .find(|(i, _)| i == id)
            .map(|(_, n)| n.clone())
            .unwrap_or_else(|| id.split("::@").next().unwrap_or(id).to_string());
        links.push(name);
    }
    let name = match text(t, "name") {
        "" => text(listed, "name"),
        name => name,
    };
    Target {
        name: name.to_string(),
        id: text(listed, "id").to_string(),
        kind: TargetKind::parse(text(t, "type")),
        artifacts,
        sources,
        folder,
        defined_at,
        links,
        project,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_framework_is_told_by_what_a_binary_links() {
        let gt = |links: &[&str]| framework_of(links.iter().copied());
        assert_eq!(
            gt(&[
                "/nix/store/x-gtest-1.17.0/lib/libgtest_main.so.1.17.0",
                "pthread"
            ]),
            Some(Framework::GoogleTest)
        );
        assert_eq!(gt(&["lib/libgmock.a"]), Some(Framework::GoogleTest));
        assert_eq!(gt(&["-lgtest"]), Some(Framework::GoogleTest));
        assert_eq!(gt(&["gtest_main"]), Some(Framework::GoogleTest));
        assert_eq!(gt(&["GTest::gtest_main"]), Some(Framework::GoogleTest));
        assert_eq!(
            gt(&["C:/vcpkg/installed/x64-windows/lib/gtest.lib"]),
            Some(Framework::GoogleTest)
        );
        assert_eq!(gt(&["Catch2WithMain", "Catch2"]), Some(Framework::Catch2));
        assert_eq!(gt(&["/usr/lib/libCatch2Main.a"]), Some(Framework::Catch2));
        assert_eq!(gt(&["mathlib", "-lm", "/usr/lib/libz.so"]), None);
        assert_eq!(gt(&[]), None);
    }

    #[test]
    fn a_folder_without_a_reply_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let e = Reply::read(dir.path()).unwrap_err();
        assert!(e.contains("no reply"), "{e}");
        assert!(!has_reply(dir.path()));
        write_query(dir.path()).unwrap();
        let written = std::fs::read_to_string(query_file(dir.path())).unwrap();
        assert_eq!(written, QUERY);
        assert!(query_file(dir.path()).ends_with(".cmake/api/v1/query/client-weep/query.json"));
        // Written once.
        write_query(dir.path()).unwrap();
        // The newest index wins.
        let reply = api_dir(dir.path()).join("reply");
        std::fs::create_dir_all(&reply).unwrap();
        for n in [
            "index-2026-01-01T00-00-00-0000.json",
            "index-2026-12-14T05-19-37-0311.json",
        ] {
            std::fs::write(reply.join(n), "{}").unwrap();
        }
        std::fs::write(reply.join("target-x.json"), "{}").unwrap();
        assert!(reply_index(dir.path())
            .unwrap()
            .ends_with("index-2026-12-14T05-19-37-0311.json"));
        assert!(Reply::read(dir.path())
            .unwrap_err()
            .contains("no code model"));
    }
}
