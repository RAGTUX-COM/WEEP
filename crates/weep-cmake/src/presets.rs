//! `CMakePresets.json` and `CMakeUserPresets.json` (`cmake-presets(7)`):
//! the configure presets (a build folder, a generator, cache variables)
//! and the build presets (a configure preset's build of some targets in a
//! configuration), read as far as WEEP uses them: which presets there
//! are, which show (not `hidden`, their `condition` true on this host),
//! and the build folder a configure preset names, its `inherits` and
//! macros resolved. CMake itself runs a preset; WEEP only passes its name.

use serde_json::Value;
use std::path::{Path, PathBuf};

/// A configure preset, as written (its parents not yet laid under it).
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigurePreset {
    pub name: String,
    pub display_name: Option<String>,
    pub hidden: bool,
    pub inherits: Vec<String>,
    pub binary_dir: Option<String>,
    pub generator: Option<String>,
    pub condition: Option<Value>,
    /// The folder of the file it is in (`${fileDir}`).
    pub file_dir: PathBuf,
}

/// A build preset, as written.
#[derive(Clone, Debug, PartialEq)]
pub struct BuildPreset {
    pub name: String,
    pub display_name: Option<String>,
    pub hidden: bool,
    pub inherits: Vec<String>,
    pub configure_preset: Option<String>,
    pub configuration: Option<String>,
    pub condition: Option<Value>,
}

/// The presets of a source folder: its `CMakePresets.json`, then its
/// `CMakeUserPresets.json`, each with the files it `include`s.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Presets {
    pub configure: Vec<ConfigurePreset>,
    pub build: Vec<BuildPreset>,
}

/// The two files CMake reads in a source folder.
pub const FILES: [&str; 2] = ["CMakePresets.json", "CMakeUserPresets.json"];

/// CMake's `${hostSystemName}` on the machine WEEP runs on.
pub fn host_system_name() -> &'static str {
    if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "Darwin"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else if cfg!(target_os = "freebsd") {
        "FreeBSD"
    } else {
        "Unknown"
    }
}

fn strings(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|s| s.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

fn word(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

impl Presets {
    /// The presets of the folder `source`; `Ok` with none where neither
    /// file is there. A file that does not parse is an error naming it.
    pub fn read(source: &Path) -> Result<Presets, String> {
        let mut presets = Presets::default();
        let mut seen = Vec::new();
        for name in FILES {
            presets.read_file(&source.join(name), &mut seen, 0)?;
        }
        Ok(presets)
    }

    /// Whether the folder has a presets file at all.
    pub fn exist(source: &Path) -> bool {
        FILES.iter().any(|f| source.join(f).is_file())
    }

    fn read_file(
        &mut self,
        file: &Path,
        seen: &mut Vec<PathBuf>,
        depth: usize,
    ) -> Result<(), String> {
        if depth > 8 || seen.contains(&file.to_path_buf()) {
            return Ok(());
        }
        let text = match std::fs::read_to_string(file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && depth == 0 => return Ok(()),
            Err(e) => return Err(format!("{}: {e}", file.display())),
        };
        seen.push(file.to_path_buf());
        let v: Value =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
        let dir = file.parent().unwrap_or(Path::new("")).to_path_buf();
        for p in v
            .get("configurePresets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(name) = word(p, "name") else {
                continue;
            };
            self.configure.push(ConfigurePreset {
                name,
                display_name: word(p, "displayName"),
                hidden: p.get("hidden").and_then(Value::as_bool).unwrap_or(false),
                inherits: strings(p.get("inherits")),
                binary_dir: word(p, "binaryDir"),
                generator: word(p, "generator"),
                condition: p.get("condition").cloned(),
                file_dir: dir.clone(),
            });
        }
        for p in v
            .get("buildPresets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(name) = word(p, "name") else {
                continue;
            };
            self.build.push(BuildPreset {
                name,
                display_name: word(p, "displayName"),
                hidden: p.get("hidden").and_then(Value::as_bool).unwrap_or(false),
                inherits: strings(p.get("inherits")),
                configure_preset: word(p, "configurePreset"),
                configuration: word(p, "configuration"),
                condition: p.get("condition").cloned(),
            });
        }
        for include in strings(v.get("include")) {
            let path = dir.join(include);
            self.read_file(&path, seen, depth + 1)?;
        }
        Ok(())
    }

    fn configure_named(&self, name: &str) -> Option<&ConfigurePreset> {
        self.configure.iter().find(|p| p.name == name)
    }

    fn build_named(&self, name: &str) -> Option<&BuildPreset> {
        self.build.iter().find(|p| p.name == name)
    }

    /// A configure preset's field, its own else the first parent's that
    /// has it (depth first, as CMake lays them).
    fn configure_field<T>(
        &self,
        name: &str,
        field: &dyn Fn(&ConfigurePreset) -> Option<T>,
        depth: usize,
    ) -> Option<T> {
        let p = self.configure_named(name)?;
        if let Some(v) = field(p) {
            return Some(v);
        }
        if depth > 16 {
            return None;
        }
        p.inherits
            .iter()
            .find_map(|parent| self.configure_field(parent, field, depth + 1))
    }

    fn build_field<T>(
        &self,
        name: &str,
        field: &dyn Fn(&BuildPreset) -> Option<T>,
        depth: usize,
    ) -> Option<T> {
        let p = self.build_named(name)?;
        if let Some(v) = field(p) {
            return Some(v);
        }
        if depth > 16 {
            return None;
        }
        p.inherits
            .iter()
            .find_map(|parent| self.build_field(parent, field, depth + 1))
    }

    /// The configure presets a user may pick: not hidden, their
    /// condition true here, in the files' order.
    pub fn visible_configure(&self, source: &Path) -> Vec<&ConfigurePreset> {
        self.configure
            .iter()
            .filter(|p| !p.hidden)
            .filter(|p| {
                let condition = self.configure_field(&p.name, &|q| q.condition.clone(), 0);
                condition.is_none_or(|c| self.holds(&c, &p.name, source))
            })
            .collect()
    }

    /// The build presets a user may pick, each with its configure preset.
    pub fn visible_build(&self, source: &Path) -> Vec<(&BuildPreset, Option<String>)> {
        self.build
            .iter()
            .filter(|p| !p.hidden)
            .filter(|p| {
                let condition = self.build_field(&p.name, &|q| q.condition.clone(), 0);
                condition.is_none_or(|c| self.holds(&c, &p.name, source))
            })
            .map(|p| (p, self.configure_of_build(&p.name)))
            .collect()
    }

    /// The configure preset a build preset builds.
    pub fn configure_of_build(&self, build: &str) -> Option<String> {
        self.build_field(build, &|p| p.configure_preset.clone(), 0)
    }

    /// The configuration a build preset builds (`Debug`), if it says.
    pub fn configuration_of_build(&self, build: &str) -> Option<String> {
        self.build_field(build, &|p| p.configuration.clone(), 0)
    }

    pub fn generator(&self, name: &str) -> Option<String> {
        self.configure_field(name, &|p| p.generator.clone(), 0)
    }

    /// The build folder of the configure preset `name`, absolute: its
    /// `binaryDir` (or a parent's) with the macros expanded, against the
    /// source folder when relative. `None` where no preset in the line
    /// names one (CMake 3.21 lets `-B` say it then).
    pub fn binary_dir(&self, name: &str, source: &Path) -> Option<PathBuf> {
        let (dir, file_dir) = self.configure_field(
            name,
            &|p| p.binary_dir.clone().map(|d| (d, p.file_dir.clone())),
            0,
        )?;
        let expanded = self.expand(&dir, name, source, Some(&file_dir));
        let path = PathBuf::from(expanded);
        Some(if path.is_absolute() {
            path
        } else {
            source.join(path)
        })
    }

    /// A preset's macros expanded (`${sourceDir}`, `${presetName}`,
    /// `$env{X}`, ...); an unknown one is left as written.
    pub fn expand(
        &self,
        text: &str,
        preset: &str,
        source: &Path,
        file_dir: Option<&Path>,
    ) -> String {
        let generator = self.generator(preset).unwrap_or_default();
        expand(text, preset, source, file_dir, &generator, &|name| {
            std::env::var(name).ok()
        })
    }

    /// Whether a preset's `condition` holds on this host.
    fn holds(&self, c: &Value, preset: &str, source: &Path) -> bool {
        let x = |v: &Value| v.as_str().map(|s| self.expand(s, preset, source, None));
        match c {
            Value::Null => true,
            Value::Bool(b) => *b,
            _ => match c.get("type").and_then(Value::as_str).unwrap_or("") {
                "const" => c.get("value").and_then(Value::as_bool).unwrap_or(true),
                "equals" | "notEquals" => {
                    let same = c.get("lhs").and_then(x) == c.get("rhs").and_then(x);
                    same == (c["type"] == "equals")
                }
                "inList" | "notInList" => {
                    let s = c.get("string").and_then(x);
                    let found = c
                        .get("list")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .any(|item| x(item) == s);
                    found == (c["type"] == "inList")
                }
                "anyOf" => c
                    .get("conditions")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .any(|c| self.holds(c, preset, source)),
                "allOf" => c
                    .get("conditions")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .all(|c| self.holds(c, preset, source)),
                "not" => !c
                    .get("condition")
                    .is_some_and(|c| self.holds(c, preset, source)),
                // `matches` and anything newer: shown, CMake decides.
                _ => true,
            },
        }
    }
}

/// [`Presets::expand`] with the environment handed in.
pub fn expand(
    text: &str,
    preset: &str,
    source: &Path,
    file_dir: Option<&Path>,
    generator: &str,
    env: &dyn Fn(&str) -> Option<String>,
) -> String {
    let source_text = source.display().to_string();
    let parent = source
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let dir_name = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let close = tail.find('}');
        let replaced = close.and_then(|end| {
            let token = &tail[..=end];
            let value = match token {
                "${sourceDir}" => Some(source_text.clone()),
                "${sourceParentDir}" => Some(parent.clone()),
                "${sourceDirName}" => Some(dir_name.clone()),
                "${presetName}" => Some(preset.to_string()),
                "${generator}" => Some(generator.to_string()),
                "${hostSystemName}" => Some(host_system_name().to_string()),
                "${fileDir}" => file_dir.map(|d| d.display().to_string()),
                "${dollar}" => Some("$".to_string()),
                "${pathListSep}" => Some(if cfg!(windows) { ";" } else { ":" }.to_string()),
                _ => token
                    .strip_prefix("$env{")
                    .or_else(|| token.strip_prefix("$penv{"))
                    .and_then(|t| t.strip_suffix('}'))
                    .map(|name| env(name).unwrap_or_default()),
            }?;
            Some((value, end + 1))
        });
        match replaced {
            Some((value, len)) => {
                out.push_str(&value);
                rest = &tail[len..];
            }
            None => {
                out.push('$');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

impl Presets {
    /// What a list shows for a configure preset: its `displayName`, else
    /// its name.
    pub fn display_name_of(&self, name: &str) -> String {
        self.configure_named(name)
            .and_then(|p| p.display_name.clone())
            .unwrap_or_else(|| name.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macros_are_expanded_and_unknown_ones_kept() {
        let env = |name: &str| (name == "HOME").then(|| "/home/u".to_string());
        let src = Path::new("/w/proj");
        let x = |t: &str| {
            expand(
                t,
                "dev",
                src,
                Some(Path::new("/w/proj/cmake")),
                "Ninja",
                &env,
            )
        };
        assert_eq!(
            x("${sourceDir}/out/build/${presetName}"),
            "/w/proj/out/build/dev"
        );
        assert_eq!(x("${sourceParentDir}/b-${sourceDirName}"), "/w/b-proj");
        assert_eq!(x("$env{HOME}/b/$penv{NOPE}x"), "/home/u/b/x");
        assert_eq!(x("${fileDir}/${generator}"), "/w/proj/cmake/Ninja");
        assert_eq!(
            x("${dollar}{presetName} ${vendor} $ end"),
            "${presetName} ${vendor} $ end"
        );
        assert_eq!(x("${hostSystemName}"), host_system_name());
    }

    #[test]
    fn a_presets_folder_and_parents_are_resolved() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path();
        std::fs::write(
            src.join("CMakePresets.json"),
            r#"{
  "version": 6,
  "include": ["more/presets.json"],
  "configurePresets": [
    {"name": "base", "hidden": true, "generator": "Ninja",
     "binaryDir": "${sourceDir}/out/build/${presetName}"},
    {"name": "debug", "inherits": "base", "displayName": "Debug"},
    {"name": "release", "inherits": ["base"], "binaryDir": "rel"},
    {"name": "win", "inherits": "base",
     "condition": {"type": "equals", "lhs": "${hostSystemName}", "rhs": "Windows"}},
    {"name": "not-win", "inherits": "base",
     "condition": {"type": "notEquals", "lhs": "${hostSystemName}", "rhs": "Windows"}},
    {"name": "bare"}
  ],
  "buildPresets": [
    {"name": "debug-build", "configurePreset": "debug", "configuration": "Debug"},
    {"name": "child", "inherits": "debug-build"},
    {"name": "hidden-build", "hidden": true, "configurePreset": "debug"}
  ]
}"#,
        )
        .unwrap();
        std::fs::create_dir(src.join("more")).unwrap();
        std::fs::write(
            src.join("more/presets.json"),
            r#"{"version": 6, "configurePresets": [{"name": "inc", "binaryDir": "${fileDir}/b"}]}"#,
        )
        .unwrap();
        std::fs::write(
            src.join("CMakeUserPresets.json"),
            r#"{"version": 6, "configurePresets": [{"name": "mine", "inherits": "debug"}]}"#,
        )
        .unwrap();
        let p = Presets::read(src).unwrap();
        assert!(Presets::exist(src));
        let names: Vec<&str> = p
            .visible_configure(src)
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        let windows = cfg!(windows);
        let mut want = vec!["debug", "release"];
        want.push(if windows { "win" } else { "not-win" });
        want.extend(["bare", "inc", "mine"]);
        assert_eq!(names, want);
        assert_eq!(
            p.binary_dir("debug", src),
            Some(src.join("out/build/debug"))
        );
        assert_eq!(p.binary_dir("mine", src), Some(src.join("out/build/mine")));
        assert_eq!(p.binary_dir("release", src), Some(src.join("rel")));
        assert_eq!(p.binary_dir("inc", src), Some(src.join("more").join("b")));
        assert_eq!(p.binary_dir("bare", src), None);
        assert_eq!(p.binary_dir("nope", src), None);
        assert_eq!(p.generator("mine").as_deref(), Some("Ninja"));
        let builds: Vec<(&str, Option<String>)> = p
            .visible_build(src)
            .into_iter()
            .map(|(b, c)| (b.name.as_str(), c))
            .collect();
        assert_eq!(
            builds,
            [
                ("debug-build", Some("debug".to_string())),
                ("child", Some("debug".to_string()))
            ]
        );
        assert_eq!(p.configuration_of_build("child").as_deref(), Some("Debug"));
        assert_eq!(p.display_name_of("debug"), "Debug");
        assert_eq!(p.display_name_of("release"), "release");
    }

    #[test]
    fn no_file_is_no_preset_and_a_broken_one_says_so() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Presets::read(dir.path()).unwrap(), Presets::default());
        assert!(!Presets::exist(dir.path()));
        std::fs::write(dir.path().join("CMakePresets.json"), "{").unwrap();
        let e = Presets::read(dir.path()).unwrap_err();
        assert!(e.contains("CMakePresets.json"), "{e}");
    }
}
