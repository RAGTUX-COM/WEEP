//! Fleet's three Docker rows as `docker` command lines (`docs/docker.md`):
//!
//! ```json
//! { "type": "docker-build", "name": "image", "file": "Dockerfile", "buildOptions": "-t shop:dev" }
//! { "type": "docker-run", "name": "run it", "imageIdOrName": "shop:dev", "runOptions": "--rm -p 127.0.0.1:8080:80" }
//! { "type": "docker-compose-up", "name": "up", "files": ["compose.yaml"], "services": ["web"], "upOptions": "--build" }
//! ```
//!
//! The options are read as an array or as one string of words
//! (`node::split_words`), and so are `files` and `services`. A file is
//! relative to the workspace.

use crate::config::{Command, RunConfig};
use serde_json::Value;
use std::path::Path;

pub const BUILD: &str = "docker-build";
pub const RUN: &str = "docker-run";
pub const COMPOSE_UP: &str = "docker-compose-up";

pub fn is_row(kind: &str) -> bool {
    matches!(kind, BUILD | RUN | COMPOSE_UP)
}

/// `docker build`'s flags that take no value: any other flag written
/// without `=` has the next word as its own.
const BUILD_SWITCHES: &[&str] = &[
    "--check",
    "--compress",
    "--debug",
    "--force-rm",
    "--load",
    "--no-cache",
    "--pull",
    "--push",
    "--quiet",
    "--rm",
    "--squash",
];

/// Whether `docker build`'s words name the folder it builds from, which is
/// their one word that is no flag and no flag's value.
fn names_context(words: &[String]) -> bool {
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if word == "-" || !word.starts_with('-') {
            return true;
        }
        let takes = if word.starts_with("--") {
            !word.contains('=') && !BUILD_SWITCHES.contains(&word.as_str())
        } else {
            // `-t name`; `-tname`, `-q` and `-D` stand alone.
            word.len() == 2 && !matches!(word.as_str(), "-q" | "-D")
        };
        if takes {
            words.next();
        }
    }
    false
}

/// A field as words: an array's own, or a string split; a whole string
/// where `one` (a path may hold a blank).
fn words(config: &RunConfig, key: &str, one: bool, x: &dyn Fn(&str) -> String) -> Vec<String> {
    match config.rest.get(key) {
        Some(Value::String(text)) if one => vec![x(text)],
        Some(Value::String(text)) => crate::node::split_words(text)
            .iter()
            .map(|w| x(w))
            .collect(),
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).map(x).collect(),
        _ => Vec::new(),
    }
    .into_iter()
    .filter(|w| !w.is_empty())
    .collect()
}

/// The program and its arguments for one of the three.
pub fn row_line(
    config: &RunConfig,
    root: &Path,
    x: &dyn Fn(&str) -> String,
) -> Result<(String, Vec<String>), String> {
    // As written where the row runs in the root, whole where it runs
    // somewhere else.
    let placed = |file: String| match &config.working_dir {
        Some(dir) if !dir.is_empty() => root.join(file).to_string_lossy().into_owned(),
        _ => file,
    };
    let mut args: Vec<String> = Vec::new();
    match config.kind.as_str() {
        BUILD => {
            let file = words(config, "file", true, x)
                .pop()
                .map_or_else(|| placed("Dockerfile".into()), placed);
            let options = words(config, "buildOptions", false, x);
            // The Dockerfile's own folder is what it is built from, unless
            // the options name another.
            let folder = Path::new(&file)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| ".".into());
            let context = (!names_context(&options)).then_some(folder);
            args.extend(["build".into(), "-f".into(), file]);
            args.extend(options);
            args.extend(context);
        }
        RUN => {
            let image = words(config, "imageIdOrName", true, x)
                .pop()
                .ok_or_else(|| {
                    format!(
                        "'{}' needs \"imageIdOrName\": the image to run",
                        config.name
                    )
                })?;
            args.push("run".into());
            args.extend(words(config, "runOptions", false, x));
            args.push(image);
        }
        _ => {
            args.push("compose".into());
            for file in words(config, "files", true, x) {
                args.extend(["-f".into(), placed(file)]);
            }
            args.push("up".into());
            args.extend(words(config, "upOptions", false, x));
            args.extend(words(config, "services", false, x));
        }
    }
    Ok(("docker".into(), args))
}

/// Puts the program the user's own `docker.executable.path` names into a
/// Docker row's command; the run tab goes on saying `docker`.
pub fn apply(kind: &str, command: &mut Command, program: Option<&str>) {
    if let (true, Some(program)) = (is_row(kind), program) {
        command.program = program.to_string();
    }
}

/// Whether a line a Docker row wrote to its standard error is the progress
/// Docker says there, not an error: a build's steps (BuildKit's `#5 …`),
/// and what Compose does to its objects (` Container a-1 Started`). Every
/// other line, a container's own errors with them, is not.
pub fn is_progress(kind: &str, line: &str) -> bool {
    if !matches!(kind, BUILD | COMPOSE_UP) {
        return false;
    }
    let mut words = line.split_whitespace();
    let Some(first) = words.next() else {
        return true;
    };
    if let Some(step) = first.strip_prefix('#') {
        return !step.is_empty()
            && step.bytes().all(|b| b.is_ascii_digit())
            && words
                .next()
                .is_none_or(|w| w.trim_end_matches(':') != "ERROR");
    }
    // One object, its name (without a blank) and one word for its state.
    kind == COMPOSE_UP
        && line.starts_with(' ')
        && matches!(first, "Container" | "Network" | "Volume" | "Image")
        && words.next().is_some()
        && words.next().is_some_and(|state| {
            state.starts_with(|c: char| c.is_ascii_uppercase()) && state != "Error"
        })
        && words.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn progress_is_told_from_errors() {
        for line in [
            "#0 building with \"desktop-linux\" instance using docker driver",
            "#1 [internal] load build definition from Dockerfile",
            "#12 0.312 a line a RUN step printed",
            "#1 DONE 0.1s",
            "",
        ] {
            assert!(is_progress(BUILD, line), "{line}");
            assert!(is_progress(COMPOSE_UP, line), "{line}");
            assert!(!is_progress(RUN, line), "{line}");
        }
        for line in [
            " Network shop_default Creating",
            " Container shop-web-1 Started",
        ] {
            assert!(is_progress(COMPOSE_UP, line), "{line}");
            assert!(!is_progress(BUILD, line), "{line}");
        }
        for line in [
            "#5 ERROR: process \"/bin/sh -c false\" did not complete successfully: exit code: 1",
            "ERROR: failed to solve: process did not complete",
            "#include is no step",
            "# a note",
            " Container shop-web-1 Error",
            " Container shop-web-1 Error response from daemon",
            "Error response from daemon: Conflict.",
            "web-1  | Container a Started",
            "service \"web\" has neither an image nor a build context specified",
        ] {
            assert!(!is_progress(BUILD, line), "{line}");
            assert!(!is_progress(COMPOSE_UP, line), "{line}");
        }
    }

    fn line(row: Value) -> String {
        let config: RunConfig = serde_json::from_value(row).unwrap();
        let command = config.command(Path::new("/w"), None).unwrap();
        assert_eq!(command.program, "docker");
        command.args.join("|")
    }

    #[test]
    fn a_build_is_from_the_dockerfiles_folder_unless_told() {
        let build = |file: &str, options: Value| {
            line(json!({"type": BUILD, "name": "b", "file": file, "buildOptions": options}))
        };
        assert_eq!(
            build("Dockerfile", json!("-t a:b --no-cache --build-arg 'X=1 2'")),
            "build|-f|Dockerfile|-t|a:b|--no-cache|--build-arg|X=1 2|."
        );
        assert_eq!(
            build("api/Dockerfile", json!([])),
            "build|-f|api/Dockerfile|api"
        );
        assert_eq!(
            build("api/Dockerfile", json!("-q --tag=x ..")),
            "build|-f|api/Dockerfile|-q|--tag=x|.."
        );
        assert_eq!(
            line(json!({"type": BUILD, "name": "b"})),
            "build|-f|Dockerfile|."
        );
        // Run somewhere else, its files are the workspace's still.
        let moved = line(json!({"type": BUILD, "name": "b", "file": "a/D", "workingDir": "sub"}));
        let root = Path::new("/w").join("a/D");
        assert!(moved.contains(&*root.to_string_lossy()), "{moved}");
    }

    #[test]
    fn a_run_is_its_options_then_the_image() {
        assert_eq!(
            line(
                json!({"type": RUN, "name": "r", "imageIdOrName": "a:b", "runOptions": "--rm -p 1:1"})
            ),
            "run|--rm|-p|1:1|a:b"
        );
        let bare: RunConfig = serde_json::from_value(json!({"type": RUN, "name": "r"})).unwrap();
        let said = bare.command(Path::new("/w"), None).unwrap_err();
        assert!(said.contains("imageIdOrName"), "{said}");
    }

    #[test]
    fn compose_takes_its_files_options_and_services() {
        assert_eq!(
            line(json!({
                "type": COMPOSE_UP, "name": "u",
                "files": ["compose.yaml", "my files/b.yaml"],
                "services": "web db",
                "upOptions": "--build",
            })),
            "compose|-f|compose.yaml|-f|my files/b.yaml|up|--build|web|db"
        );
        assert_eq!(line(json!({"type": COMPOSE_UP, "name": "u"})), "compose|up");
    }

    #[test]
    fn the_users_program_is_put_in_for_these_rows_alone() {
        let config: RunConfig =
            serde_json::from_value(json!({"type": COMPOSE_UP, "name": "u"})).unwrap();
        let mut command = config.command(Path::new("/w"), None).unwrap();
        let shown = command.display.clone();
        apply("command", &mut command, Some("/opt/docker"));
        assert_eq!(command.program, "docker");
        apply(COMPOSE_UP, &mut command, Some("/opt/docker"));
        assert_eq!(command.program, "/opt/docker");
        assert_eq!(command.display, shown);
    }
}
