//! The launcher's command line: what a `weep.cmake` or `weep.ctest` row
//! resolves to (`weep_run::cmake`), and what the launcher
//! ([`crate::launcher::main`], WEEP's own program called with
//! [`FLAG`] first) reads back. One process does what `cargo run` does for
//! cargo: configure when the build folder has no reply yet, build, then
//! run what was built; so a run tab, a `dependsOn` chain, the Tests tool
//! and the debugger's build each start one command.
//!
//! `<weep> --weep-cmake <action> --source <dir> --build <dir> [--preset
//! <name>] [--build-preset <name>] [--config <name>] [--generator <name>]
//! [--target <name> | --file <path>] [--coverage-of <dir>] [--markers]
//! [-- <arguments>...]`

use std::path::PathBuf;

/// The first argument that makes WEEP the launcher.
pub const FLAG: &str = "--weep-cmake";

/// The line the launcher prints on standard output, with [`Call::markers`],
/// once the build is over and before the program starts: what a test
/// run's reader takes as the build's end. A run that never prints it
/// failed to configure or to build.
pub const BUILT: &str = "##weep-cmake: built";

/// What the launcher does after configuring (when the folder needs it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Configure (again) and stop.
    Configure,
    /// Build the target, or everything without one.
    Build,
    /// Build the target and run its executable with the arguments.
    Run,
    /// Build the target and print its executable as cargo's
    /// `compiler-artifact` message, the form the debugger's build reads
    /// (`weep_run::cargo::parse_message`).
    Artifact,
    /// Build everything and run `ctest` in the build folder with the
    /// arguments.
    Ctest,
    /// List CTest's tests in the build folder as it is, with `ctest`'s own
    /// arguments ([`crate::discovered::list`]).
    CtestList,
}

impl Action {
    pub fn word(self) -> &'static str {
        match self {
            Action::Configure => "configure",
            Action::Build => "build",
            Action::Run => "run",
            Action::Artifact => "artifact",
            Action::Ctest => "ctest",
            Action::CtestList => "ctest-list",
        }
    }

    pub fn parse(word: &str) -> Option<Action> {
        [
            Action::Configure,
            Action::Build,
            Action::Run,
            Action::Artifact,
            Action::Ctest,
            Action::CtestList,
        ]
        .into_iter()
        .find(|a| a.word() == word)
    }
}

/// One call of the launcher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub action: Action,
    /// The top `CMakeLists.txt`'s folder.
    pub source: PathBuf,
    /// The build folder (`crate::folder`'s decision).
    pub build: PathBuf,
    /// The configure preset WEEP configures with (`cmake --preset`).
    pub preset: Option<String>,
    /// The build preset WEEP builds with (`cmake --build --preset`).
    pub build_preset: Option<String>,
    /// A multi-configuration generator's configuration (`--config`,
    /// `ctest -C`); `Debug` where none is named
    /// ([`crate::launcher::DEFAULT_CONFIG`]).
    pub config: Option<String>,
    /// The generator a first configure of WEEP's own folder uses (Ninja
    /// when it is on `PATH`); `None`: CMake's default.
    pub generator: Option<String>,
    /// The target to build and run.
    pub target: Option<String>,
    /// Instead of a target: a source file, the target being the
    /// executable that compiles it (known once configured).
    pub file: Option<PathBuf>,
    /// `build` is a coverage run's instrumented folder, made beside this
    /// one, the user's ([`crate::cover`]).
    pub coverage_of: Option<PathBuf>,
    /// Print [`BUILT`] after the build.
    pub markers: bool,
    /// The program's (or `ctest`'s) own arguments.
    pub args: Vec<String>,
}

impl Call {
    /// A call with nothing but its action and folders.
    pub fn new(action: Action, source: PathBuf, build: PathBuf) -> Call {
        Call {
            action,
            source,
            build,
            preset: None,
            build_preset: None,
            config: None,
            generator: None,
            target: None,
            file: None,
            coverage_of: None,
            markers: false,
            args: Vec::new(),
        }
    }

    /// The arguments after the program (starting with [`FLAG`]).
    pub fn to_args(&self) -> Vec<String> {
        let mut out = vec![FLAG.to_string(), self.action.word().to_string()];
        let mut pair = |flag: &str, value: String| {
            out.push(flag.to_string());
            out.push(value);
        };
        pair("--source", self.source.display().to_string());
        pair("--build", self.build.display().to_string());
        let options = [
            ("--preset", &self.preset),
            ("--build-preset", &self.build_preset),
            ("--config", &self.config),
            ("--generator", &self.generator),
            ("--target", &self.target),
        ];
        for (flag, value) in options {
            if let Some(v) = value {
                pair(flag, v.clone());
            }
        }
        if let Some(f) = &self.file {
            pair("--file", f.display().to_string());
        }
        if let Some(of) = &self.coverage_of {
            pair("--coverage-of", of.display().to_string());
        }
        if self.markers {
            out.push("--markers".into());
        }
        if !self.args.is_empty() {
            out.push("--".into());
            out.extend(self.args.iter().cloned());
        }
        out
    }

    /// A call from the arguments after the program; `None` unless they
    /// start with [`FLAG`] and read whole.
    pub fn parse<S: AsRef<str>>(args: &[S]) -> Option<Call> {
        let mut it = args.iter().map(AsRef::as_ref);
        if it.next()? != FLAG {
            return None;
        }
        let action = Action::parse(it.next()?)?;
        let mut call = Call::new(action, PathBuf::new(), PathBuf::new());
        let mut source = None;
        let mut build = None;
        while let Some(word) = it.next() {
            match word {
                "--" => {
                    call.args = it.map(str::to_string).collect();
                    break;
                }
                "--markers" => call.markers = true,
                "--source" => source = Some(PathBuf::from(it.next()?)),
                "--build" => build = Some(PathBuf::from(it.next()?)),
                "--preset" => call.preset = Some(it.next()?.to_string()),
                "--build-preset" => call.build_preset = Some(it.next()?.to_string()),
                "--config" => call.config = Some(it.next()?.to_string()),
                "--generator" => call.generator = Some(it.next()?.to_string()),
                "--target" => call.target = Some(it.next()?.to_string()),
                "--file" => call.file = Some(PathBuf::from(it.next()?)),
                "--coverage-of" => call.coverage_of = Some(PathBuf::from(it.next()?)),
                _ => return None,
            }
        }
        call.source = source?;
        call.build = build?;
        Some(call)
    }

    /// What a run tab shows for the call, as the commands it stands for
    /// read (`cmake --build build --target hello && build/hello 1 2`;
    /// the configure that may come first is not said).
    pub fn display(&self) -> String {
        if self.action == Action::CtestList {
            return format!("ctest {}", self.args.join(" "));
        }
        let build = self.build.display().to_string();
        let mut words = vec!["cmake".to_string()];
        match self.action {
            Action::Configure => match &self.preset {
                Some(p) => words.extend(["--preset".into(), p.clone()]),
                None => words.extend([
                    "-S".into(),
                    self.source.display().to_string(),
                    "-B".into(),
                    build,
                ]),
            },
            _ => {
                words.push("--build".into());
                match &self.build_preset {
                    Some(p) => words.extend(["--preset".into(), p.clone()]),
                    None => words.push(build),
                }
                if let Some(t) = &self.target {
                    words.extend(["--target".into(), t.clone()]);
                } else if let Some(f) = &self.file {
                    words.push(format!("--target <the executable of {}>", f.display()));
                }
                if let Some(c) = &self.config {
                    words.extend(["--config".into(), c.clone()]);
                }
            }
        }
        let mut line = words.join(" ");
        let tail = |line: &mut String, program: &str, args: &[String]| {
            line.push_str(" && ");
            line.push_str(program);
            for a in args {
                line.push(' ');
                line.push_str(a);
            }
        };
        match self.action {
            Action::Run => {
                let program = self.target.clone().unwrap_or_else(|| "<executable>".into());
                tail(&mut line, &program, &self.args);
            }
            Action::Ctest => {
                let mut args = vec!["--test-dir".to_string(), self.build.display().to_string()];
                args.extend(self.args.iter().cloned());
                tail(&mut line, "ctest", &args);
            }
            _ => {}
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_reads_back_as_it_was_written() {
        let mut call = Call::new(Action::Run, "/w".into(), "/w/build".into());
        assert_eq!(
            call.to_args(),
            [
                "--weep-cmake",
                "run",
                "--source",
                "/w",
                "--build",
                "/w/build"
            ]
        );
        assert_eq!(Call::parse(&call.to_args()), Some(call.clone()));
        call.preset = Some("dev".into());
        call.config = Some("Release".into());
        call.target = Some("hello".into());
        call.markers = true;
        call.args = vec!["--".into(), "a b".into(), "--target".into()];
        let args = call.to_args();
        assert_eq!(Call::parse(&args), Some(call.clone()));
        assert_eq!(
            call.display(),
            "cmake --build /w/build --target hello --config Release && hello -- a b --target"
        );
        let mut file = Call::new(Action::Artifact, "/w".into(), "/w/b".into());
        file.file = Some("/w/src/main.cpp".into());
        file.generator = Some("Ninja".into());
        file.coverage_of = Some("/w/mine".into());
        assert_eq!(Call::parse(&file.to_args()), Some(file));
        let ctest = Call {
            args: vec!["-R".into(), "^unit$".into()],
            ..Call::new(Action::Ctest, "/w".into(), "/w/b".into())
        };
        assert_eq!(
            ctest.display(),
            "cmake --build /w/b && ctest --test-dir /w/b -R ^unit$"
        );
        let configure = Call::new(Action::Configure, "/w".into(), "/w/b".into());
        assert_eq!(configure.display(), "cmake -S /w -B /w/b");
    }

    #[test]
    fn anything_else_is_no_call() {
        for args in [
            &[][..],
            &["run"][..],
            &["--weep-cmake"][..],
            &["--weep-cmake", "fly", "--source", "/w", "--build", "/b"][..],
            &["--weep-cmake", "run", "--source", "/w"][..],
            &["--weep-cmake", "run", "--source", "/w", "--build"][..],
            &[
                "--weep-cmake",
                "run",
                "--source",
                "/w",
                "--build",
                "/b",
                "--what",
            ][..],
            &["--weep-test-runner", "x"][..],
        ] {
            assert_eq!(Call::parse(args), None, "{args:?}");
        }
    }
}
