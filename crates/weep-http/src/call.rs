//! The launcher's command line: what a `weep.http` row runs.
//!
//! `<weep> --weep-http --root <dir> --file <file> [--request <name|#n>]
//! [--environment <name>] [--no-follow] [--timeout <seconds>]
//! [--outside-files] [--system-environment] [--ca-file <file>]`
//!
//! Nothing secret is ever on it: the launcher reads the environment files
//! itself. The last five flags come from the user's own settings (the app
//! adds them at the start); a row cannot name them.

use crate::parse::Pick;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub const FLAG: &str = "--weep-http";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub root: PathBuf,
    pub file: PathBuf,
    /// One request, or every request of the file in order.
    pub request: Option<Pick>,
    pub environment: Option<String>,
    pub follow_redirects: bool,
    /// Seconds; the sender's own where none.
    pub timeout: Option<u64>,
    pub outside_files: bool,
    pub system_environment: bool,
    /// A PEM file of authorities trusted beside the system's own.
    pub ca_file: Option<PathBuf>,
}

impl Default for Call {
    fn default() -> Call {
        Call {
            root: PathBuf::new(),
            file: PathBuf::new(),
            request: None,
            environment: None,
            follow_redirects: true,
            timeout: None,
            outside_files: false,
            system_environment: false,
            ca_file: None,
        }
    }
}

impl Call {
    pub fn to_args(&self) -> Vec<String> {
        let mut args = vec![
            FLAG.to_string(),
            "--root".into(),
            self.root.display().to_string(),
            "--file".into(),
            self.file.display().to_string(),
        ];
        if let Some(request) = &self.request {
            args.push("--request".into());
            args.push(request.text());
        }
        if let Some(environment) = &self.environment {
            args.push("--environment".into());
            args.push(environment.clone());
        }
        if !self.follow_redirects {
            args.push("--no-follow".into());
        }
        if let Some(timeout) = self.timeout {
            args.push("--timeout".into());
            args.push(timeout.to_string());
        }
        if self.outside_files {
            args.push("--outside-files".into());
        }
        if self.system_environment {
            args.push("--system-environment".into());
        }
        if let Some(file) = &self.ca_file {
            args.push("--ca-file".into());
            args.push(file.display().to_string());
        }
        args
    }

    /// The call a command line makes, if it is the launcher's.
    pub fn parse<S: AsRef<str>>(args: &[S]) -> Option<Call> {
        let mut args = args.iter().map(AsRef::as_ref);
        if args.next()? != FLAG {
            return None;
        }
        let mut call = Call::default();
        let (mut root, mut file) = (false, false);
        while let Some(arg) = args.next() {
            match arg {
                "--root" => {
                    call.root = PathBuf::from(args.next()?);
                    root = true;
                }
                "--file" => {
                    call.file = PathBuf::from(args.next()?);
                    file = true;
                }
                "--request" => call.request = Some(Pick::parse(args.next()?)),
                "--environment" => call.environment = Some(args.next()?.to_string()),
                "--no-follow" => call.follow_redirects = false,
                "--timeout" => call.timeout = Some(args.next()?.parse().ok()?),
                "--outside-files" => call.outside_files = true,
                "--system-environment" => call.system_environment = true,
                "--ca-file" => call.ca_file = Some(PathBuf::from(args.next()?)),
                _ => return None,
            }
        }
        (root && file).then_some(call)
    }

    /// The same from a process's arguments.
    pub fn parse_os(args: &[OsString]) -> Option<Call> {
        let args: Vec<String> = args
            .iter()
            .map(|a| a.to_str().map(str::to_string))
            .collect::<Option<_>>()?;
        Call::parse(&args)
    }

    /// What the run tab shows for it: the file, the request, the
    /// environment's name.
    pub fn display(&self) -> String {
        let file = self.file.strip_prefix(&self.root).unwrap_or(&self.file);
        let mut out = format!("http {}", shown_path(file));
        if let Some(request) = &self.request {
            out.push(' ');
            out.push_str(&request.text());
        }
        if let Some(environment) = &self.environment {
            out.push_str(&format!(" --environment {environment}"));
        }
        out
    }
}

fn shown_path(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
        .replace("//", "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_goes_through_its_arguments_whole() {
        let call = Call {
            root: "/w".into(),
            file: "/w/api/a.http".into(),
            request: Some(Pick::Name("log in".into())),
            environment: Some("dev".into()),
            follow_redirects: false,
            timeout: Some(5),
            outside_files: true,
            system_environment: true,
            ca_file: Some("/home/u/ca.pem".into()),
        };
        assert_eq!(Call::parse(&call.to_args()), Some(call.clone()));
        assert_eq!(call.display(), "http api/a.http log in --environment dev");
        let plain = Call {
            root: "/w".into(),
            file: "/w/a.http".into(),
            ..Call::default()
        };
        assert_eq!(
            plain.to_args(),
            ["--weep-http", "--root", "/w", "--file", "/w/a.http"]
        );
        assert_eq!(Call::parse(&plain.to_args()), Some(plain.clone()));
        assert_eq!(plain.display(), "http a.http");
    }

    #[test]
    fn another_command_line_is_no_call() {
        for args in [
            &[][..],
            &["--weep-cmake"][..],
            &["--weep-http"][..],
            &["--weep-http", "--root", "/w"][..],
            &["--weep-http", "--root", "/w", "--file"][..],
            &["--weep-http", "--root", "/w", "--file", "a", "--what"][..],
            &[
                "--weep-http",
                "--root",
                "/w",
                "--file",
                "a",
                "--timeout",
                "x",
            ][..],
        ] {
            assert_eq!(Call::parse(args), None, "{args:?}");
        }
    }
}
