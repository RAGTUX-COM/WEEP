//! WEEP's own `weep.http` rows (the HTTP client, `docs/http.md`; the type
//! and its fields are `weep_http::rows`'): the command a row runs is the
//! launcher, WEEP's own program called with `--weep-http`
//! (`weep_http::launcher`), which reads the request file and its
//! environments, sends the request and prints the response into the run
//! tab. Nothing secret is on the command line.

use crate::config::{Command, RunConfig};
use serde_json::Value;
use std::path::Path;
use weep_http::{rows, Call};

pub use weep_http::rows::{is_row, TYPE};

fn fields(config: &RunConfig, x: &dyn Fn(&str) -> String) -> rows::Fields {
    let text = |key: &str| {
        config
            .rest
            .get(key)
            .and_then(Value::as_str)
            .map(x)
            .filter(|v| !v.is_empty())
    };
    rows::Fields {
        file: text("file"),
        request: text("request"),
        // `environment` is Fleet's own field: a row's variables.
        environment: text("environmentName"),
    }
}

/// The launcher's program and arguments for a `weep.http` row, with what
/// the run tab shows for it.
pub fn row_command(
    config: &RunConfig,
    root: &Path,
    x: &dyn Fn(&str) -> String,
) -> Result<(String, Vec<String>, String), String> {
    let call = rows::call(&fields(config, x), root)?;
    let program = weep_http::launcher::program().display().to_string();
    Ok((program, call.to_args(), call.display()))
}

/// What a start adds to a row's command: the workspace's chosen
/// environment and the user's own settings. A row names none of the
/// last five.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Start {
    /// The environment for a row that names none.
    pub environment: Option<String>,
    pub follow_redirects: bool,
    /// Seconds.
    pub timeout: Option<u64>,
    pub outside_files: bool,
    pub system_environment: bool,
    /// The user's `weep.http.caFile`.
    pub ca_file: Option<std::path::PathBuf>,
}

/// Puts `start` into a `weep.http` row's resolved command; any other
/// command is left as it is.
pub fn apply(command: &mut Command, start: &Start) {
    let Some(mut call) = Call::parse(&command.args) else {
        return;
    };
    if call.environment.is_none() {
        call.environment = start.environment.clone();
    }
    call.follow_redirects = start.follow_redirects;
    call.timeout = start.timeout;
    call.outside_files = start.outside_files;
    call.system_environment = start.system_environment;
    call.ca_file = start.ca_file.clone();
    command.args = call.to_args();
    command.display = call.display();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(value: Value) -> RunConfig {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_row_resolves_to_the_launcher_and_a_start_adds_the_users_choices() {
        let root = Path::new("/w");
        let config = row(serde_json::json!({
            "type": "weep.http", "name": "login", "file": "api/a.http", "request": "login",
        }));
        let mut command = config.command(root, None).unwrap();
        assert_eq!(Path::new(&command.program), weep_http::launcher::program());
        // As the platform joins it: `/w\api/a.http` on Windows.
        let file = root.join("api/a.http").to_string_lossy().into_owned();
        assert_eq!(
            command.args,
            [
                "--weep-http",
                "--root",
                "/w",
                "--file",
                file.as_str(),
                "--request",
                "login"
            ]
        );
        assert_eq!(command.display, "http api/a.http login");
        let start = Start {
            environment: Some("dev".into()),
            follow_redirects: true,
            timeout: Some(30),
            ca_file: Some("/home/u/ca.pem".into()),
            ..Start::default()
        };
        apply(&mut command, &start);
        assert_eq!(command.display, "http api/a.http login --environment dev");
        assert_eq!(
            command.args[7..],
            [
                "--environment",
                "dev",
                "--timeout",
                "30",
                "--ca-file",
                "/home/u/ca.pem"
            ]
        );
        // The row's own environment stays; redirects off by the settings.
        let config = row(serde_json::json!({
            "type": "weep.http", "name": "all", "file": "a.http", "environmentName": "prod",
        }));
        let mut command = config.command(root, None).unwrap();
        apply(
            &mut command,
            &Start {
                environment: Some("dev".into()),
                ..Start::default()
            },
        );
        assert_eq!(command.display, "http a.http --environment prod");
        assert!(command.args.contains(&"--no-follow".to_string()));
        // A row without its file says so; another command is left alone.
        let bad = row(serde_json::json!({"type": "weep.http", "name": "x"}));
        assert!(bad.command(root, None).unwrap_err().contains("\"file\""));
        let other = row(serde_json::json!({"type": "command", "name": "c", "program": "echo"}));
        let mut command = other.command(root, None).unwrap();
        let before = command.clone();
        apply(&mut command, &start);
        assert_eq!(command.args, before.args);
    }
}
