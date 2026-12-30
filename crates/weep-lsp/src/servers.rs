//! Where a language server is on this machine. Which servers run on a
//! file is the language table's (`weep_lang`, M11): [`find`] takes a row of
//! it. Fleet's `toolchains` setting names the toolchain a workspace uses
//! (M10, `weep-toolchain`): a server whose row names a toolchain kind is
//! that toolchain's own when it has one (rustup's `rust-analyzer`
//! component), else the one on `PATH`, else rustup's through `rustup
//! which`; it then runs under the toolchain (`Client::spawn`), so its cargo
//! and rustc are the chosen ones.

use std::path::{Path, PathBuf};

/// A server to start: its presentable name, the program and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerCommand {
    pub name: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    /// The language table's row of the server, which says what is its own
    /// (its settings section, rust-analyzer's extras). Without one (a
    /// test's script) the server is treated as rust-analyzer always was.
    pub row: Option<&'static weep_lang::Server>,
    /// The web pack's step 7: what is laid over the row's
    /// `initializationOptions` at the start (Astro's `typescript.tsdk`,
    /// [`ServerCommand::set_tsdk`]).
    pub init_patch: Option<serde_json::Value>,
    /// The process's environment changed: a variable set, or with `None`
    /// removed ([`ServerCommand::set_proxy_env`]).
    pub env: Vec<(String, Option<String>)>,
}

/// The variables a proxy is named by in a process's environment, which
/// request-light (Volar's `http:` reading) reads while its settings have
/// not come yet; Node.js and npm read them too.
const PROXY_VARIABLES: [&str; 4] = ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"];
const NO_PROXY_VARIABLES: [&str; 2] = ["NO_PROXY", "no_proxy"];

impl ServerCommand {
    /// The section of `workspace/configuration` that is the server's own.
    pub fn section(&self) -> &str {
        self.row.map_or(self.name.as_str(), |r| r.section)
    }

    /// Whether the settings are also its `initializationOptions`.
    pub fn init_from_settings(&self) -> bool {
        self.row.is_none_or(|r| r.init_from_settings)
    }

    /// Else, the row's own `initializationOptions`, with what the start
    /// laid over them ([`ServerCommand::init_patch`]).
    pub fn init_options(&self) -> Option<serde_json::Value> {
        let row = serde_json::from_str(self.row?.init_options).ok();
        match (row, self.init_patch.clone()) {
            (Some(mut options), Some(patch)) => {
                merge(&mut options, patch);
                Some(options)
            }
            (options, patch) => options.or(patch),
        }
    }

    /// The web pack's step 7: tells the server which TypeScript to load,
    /// the folder holding `typescript.js` ([`tsdk`]), the row's way
    /// ([`weep_lang::Tsdk`]).
    pub fn set_tsdk(&mut self, folder: &Path) {
        let Some(row) = self.row else {
            return;
        };
        let folder = folder.display().to_string();
        match row.tsdk {
            weep_lang::Tsdk::None => {}
            weep_lang::Tsdk::Arg(prefix) => self.args.push(format!("{prefix}{folder}")),
            weep_lang::Tsdk::InitOption(path) => {
                let mut patch = serde_json::Value::String(folder);
                for part in path.rsplit('.') {
                    patch = serde_json::json!({ part: patch });
                }
                let mut all = self.init_patch.take().unwrap_or(serde_json::json!({}));
                merge(&mut all, patch);
                self.init_patch = Some(all);
            }
        }
    }

    /// The web pack's step 7: a row that takes its settings at the start
    /// too (`init_settings_at`, Svelte's) has them laid into
    /// `initializationOptions` under its key, as they are pushed: `config`
    /// its own section, `sections` the further ones ([`trusted`]'s).
    pub fn set_init_settings(
        &mut self,
        config: &serde_json::Value,
        sections: &[(String, serde_json::Value)],
    ) {
        let Some(row) = self.row else {
            return;
        };
        let Some(key) = row.init_settings_at else {
            return;
        };
        let settings = crate::client::pushed(config, row.section, sections);
        let mut all = self.init_patch.take().unwrap_or(serde_json::json!({}));
        merge(&mut all, serde_json::json!({ key: settings }));
        self.init_patch = Some(all);
    }

    /// The web pack's step 7, decision 3: a server with an `http` section
    /// whose proxy is set ([`trusted`]: the dead one unless the user's own
    /// settings turn downloads on, or the user's own) runs with that proxy
    /// in its environment too, and no `NO_PROXY`. Volar's servers set
    /// request-light's proxy only when their `workspace/configuration`
    /// request is answered, after the first files are opened; until then
    /// request-light takes the environment's. With downloads on and no
    /// proxy of the user's, the environment is left as it is.
    pub fn set_proxy_env(&mut self, sections: &[(String, serde_json::Value)]) {
        let proxy = sections
            .iter()
            .filter(|(name, _)| name == "http")
            .find_map(|(_, tree)| tree.get("proxy")?.as_str())
            .filter(|p| !p.is_empty());
        let Some(proxy) = proxy else {
            return;
        };
        self.env.retain(|(name, _)| {
            !PROXY_VARIABLES.contains(&name.as_str())
                && !NO_PROXY_VARIABLES.contains(&name.as_str())
        });
        for name in PROXY_VARIABLES {
            self.env.push((name.to_string(), Some(proxy.to_string())));
        }
        for name in NO_PROXY_VARIABLES {
            self.env.push((name.to_string(), None));
        }
    }

    /// The Java and Kotlin pack's rung 4: a row that loads plugins from
    /// files ([`weep_lang::Bundles`], JDT LS') is handed the files `find`
    /// finds for their names, as a list at the row's key in
    /// `initializationOptions`; a name `find` has no file for is left out.
    /// Nothing for any other row, nor when no file is found.
    pub fn set_bundles(&mut self, find: impl Fn(&str) -> Option<PathBuf>) {
        let Some(bundles) = self.row.and_then(|r| r.bundles.as_ref()) else {
            return;
        };
        let files: Vec<String> = bundles
            .names
            .iter()
            .filter_map(|name| find(name))
            .map(|file| file.display().to_string())
            .collect();
        if files.is_empty() {
            return;
        }
        let mut patch = serde_json::json!(files);
        for part in bundles.at.rsplit('.') {
            patch = serde_json::json!({ part: patch });
        }
        let mut all = self.init_patch.take().unwrap_or(serde_json::json!({}));
        merge(&mut all, patch);
        self.init_patch = Some(all);
    }

    /// Whether settings changes are sent whole (vtsls').
    pub fn settings_in_change(&self) -> bool {
        self.row.is_some_and(|r| r.settings_in_change)
    }

    /// The program found ([`weep_lang::Program`]) of the row, by name.
    pub fn program_row(&self) -> Option<&'static weep_lang::Program> {
        // By the whole name, else without an extension (`.exe`, `.cmd`): a
        // name with dots of its own (nixpkgs' roslyn-ls,
        // `Microsoft.CodeAnalysis.LanguageServer`) has no extension to cut.
        let file = self.program.file_name()?.to_str()?;
        let stem = self.program.file_stem()?.to_str()?;
        let programs = self.row?.programs.iter();
        programs
            .clone()
            .find(|p| p.name == file)
            .or_else(|| programs.clone().find(|p| p.name == stem))
    }

    /// Starts the program by its subcommand where the row names one and
    /// this version of it has it ([`weep_lang::Program::subcommand`]). Asks
    /// the program (`<name> --help`, a third of a second for a .NET tool),
    /// so for a server that is about to start, not for one looked for.
    pub fn settle_subcommand(&mut self) {
        let Some(program) = self.program_row() else {
            return;
        };
        let Some(sub) = &program.subcommand else {
            return;
        };
        if answers(&self.program, &[sub.name, "--help"], &self.env) {
            let own = program.args.len().min(self.args.len());
            let args = std::iter::once(&sub.name).chain(sub.args);
            self.args.splice(..own, args.map(|a| a.to_string()));
        }
    }

    /// Whether the settings are pushed to the server, not asked for (the
    /// web pack: the JSON server's row).
    pub fn push_settings(&self) -> bool {
        self.row.is_some_and(|r| r.push_settings)
    }

    /// The notifications it is sent after the handshake (the YAML pack).
    pub fn after_initialized(&self) -> &'static [&'static str] {
        self.row.map_or(&[], |r| r.after_initialized)
    }

    /// Whether the server is sent the files it watches (step 7:
    /// Tailwind's; [`crate::client::watches_files`]).
    pub fn watched_files(&self) -> bool {
        self.row.is_some_and(|r| r.watched_files)
    }

    /// Whether rust-analyzer's experimental client capabilities are sent.
    pub fn rust_analyzer(&self) -> bool {
        self.row.is_none_or(|r| r.rust_analyzer)
    }

    /// A row that keeps a state of its own (`Server::state_folder_arg`,
    /// FsAutoComplete's `--state-directory`) is given its [`state_folder`]
    /// under `cache`, made here: never the working folder, which is the
    /// project. Nothing for any other row.
    pub fn set_state_folder(&mut self, cache: &Path, root: &Path) {
        let Some(row) = self.row else {
            return;
        };
        let Some(arg) = row.state_folder_arg else {
            return;
        };
        let folder = state_folder(cache, row, root);
        let _ = std::fs::create_dir_all(&folder);
        self.args.push(arg.to_string());
        self.args.push(folder.display().to_string());
    }
}

/// The folder in WEEP's cache (`cache`) where `server` started at `root`
/// keeps its state: `server-state/<row>/<root's name>-<hash of its path>`,
/// one per server and root, the same at every start.
pub fn state_folder(cache: &Path, server: &weep_lang::Server, root: &Path) -> PathBuf {
    // FNV-1a over the path's text: the same in every build of WEEP.
    let hash = root
        .to_string_lossy()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
    let name: String = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(40)
        .collect();
    cache
        .join("server-state")
        .join(server.id)
        .join(format!("{name}-{hash:016x}"))
}

/// A server that is not on this machine: its row, the programs that
/// would have been it and the places looked in, in the order looked (rule
/// 4 of admission: WEEP says what is missing and downloads nothing by
/// itself).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    pub server: &'static weep_lang::Server,
    pub programs: Vec<&'static str>,
    pub places: Vec<&'static str>,
}

/// The places a server is looked for in, as a message names them.
pub const IN_TOOLCHAIN: &str = "in the chosen toolchain";
pub const IN_PROJECT: &str = "in the project's node_modules/.bin";
pub const IN_OWN_FOLDER: &str = "in WEEP's servers folder";
pub const ON_PATH: &str = "on PATH";
pub const THROUGH_RUSTUP: &str = "through rustup";
pub const IN_PROGRAM_FOLDERS: &str = "where its installer puts programs";

/// The Go pack: the folders a row's [`weep_lang::Server::program_folders`]
/// name on this machine, in order, each once: `$NAME` an environment
/// variable's value (every entry of a list of paths; none when it is unset
/// or empty), a leading `~` the home folder. Nothing is run (a `GOBIN` set
/// by `go env -w` lives in Go's own configuration file and is not read).
pub fn program_folders(server: &weep_lang::Server) -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    expand_folders(
        server.program_folders,
        |name| std::env::var_os(name),
        home.map(PathBuf::from),
    )
}

/// [`program_folders`] with the environment and the home folder given.
pub fn expand_folders(
    patterns: &[&str],
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
    home: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for pattern in patterns {
        let mut found: Vec<PathBuf> = Vec::new();
        if let Some(rest) = pattern.strip_prefix('$') {
            let (name, tail) = rest.split_once('/').unwrap_or((rest, ""));
            let Some(value) = var(name).filter(|v| !v.is_empty()) else {
                continue;
            };
            for entry in std::env::split_paths(&value) {
                if entry.as_os_str().is_empty() {
                    continue;
                }
                found.push(
                    tail.split('/')
                        .filter(|p| !p.is_empty())
                        .fold(entry, |d, p| d.join(p)),
                );
            }
        } else if let Some(rest) = pattern.strip_prefix('~') {
            let Some(home) = home.clone() else { continue };
            found.push(
                rest.split('/')
                    .filter(|p| !p.is_empty())
                    .fold(home, |d, p| d.join(p)),
            );
        } else {
            found.push(PathBuf::from(pattern));
        }
        for folder in found {
            if !out.contains(&folder) {
                out.push(folder);
            }
        }
    }
    out
}

impl Missing {
    /// One line for a message: "ESLint was not found: no
    /// vscode-eslint-language-server in the project's node_modules/.bin, in
    /// WEEP's servers folder or on PATH".
    pub fn summary(&self) -> String {
        let places = match self.places.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
            _ => self.places.join(""),
        };
        format!(
            "{} was not found: no {} {places}",
            self.server.name,
            self.programs.join(" or ")
        )
    }

    fn looked(&mut self, program: &'static str, place: &'static str) {
        if !self.programs.contains(&program) {
            self.programs.push(program);
        }
        if !self.places.contains(&place) {
            self.places.push(place);
        }
    }
}

/// The C# and F# pack's rung 1: what a line of `server`'s log says to the
/// user ([`weep_lang::Server::logged`]), with the entry it matched (WEEP
/// says each once a session), for a server started at `root`. A line
/// whose middle is a path outside `root` is not about the user's project
/// (roslyn-ls' own project for loose files, in the temporary folder) and
/// says nothing. Whatever comes before the entry's start in the line (its
/// time, its context) is passed over. A message of several lines (the
/// Kotlin server's, an exception with its stack) is read line by line:
/// its first line an entry knows.
pub fn logged(
    server: &'static weep_lang::Server,
    line: &str,
    root: &Path,
) -> Option<(&'static weep_lang::Reworded, String)> {
    if server.logged.is_empty() {
        return None;
    }
    line.lines().find_map(|line| {
        server.logged.iter().find_map(|entry| {
            // A log line carries a prefix of the server's own before its words
            // (roslyn-ls': the request it was in, `[project/open] `).
            let line = &line[line.find(entry.starts)?..];
            let middle = entry.middle(line)?.trim();
            let path = Path::new(middle);
            if path.is_absolute() && !path.starts_with(root) {
                return None;
            }
            Some((entry, entry.words(line)?))
        })
    })
}

/// A project `server` says it loaded that lacks what it needs
/// ([`weep_lang::ProjectSaid`]: FsAutoComplete's loaded project that was
/// never restored): the project's file and WEEP's words for it, when
/// `method` and `params` are that notification, the project is under
/// `root` and `lacks` says the file is not there. WEEP says each project
/// once a session.
pub fn project_said(
    server: &weep_lang::Server,
    method: &str,
    params: &serde_json::Value,
    root: &Path,
    lacks: &dyn Fn(&Path) -> bool,
) -> Option<(PathBuf, String)> {
    let row = server
        .project_said
        .as_ref()
        .filter(|r| r.method == method)?;
    // The message: the parameters, or JSON in a string of theirs.
    let inner;
    let message = if row.content.is_empty() {
        params
    } else {
        inner =
            serde_json::from_str::<serde_json::Value>(params.get(row.content)?.as_str()?).ok()?;
        &inner
    };
    let value = |path: &str| path.split('.').try_fold(message, |v, key| v.get(key));
    if value(row.kind_at)?.as_str()? != row.kind {
        return None;
    }
    if !row.empty_at.is_empty() && !value(row.empty_at)?.as_array()?.is_empty() {
        return None;
    }
    let project = PathBuf::from(value(row.path_at)?.as_str()?);
    if !project.is_absolute() || !project.starts_with(root) {
        return None;
    }
    let needed = project.parent()?.join(row.lacks);
    lacks(&needed).then(|| {
        let says = row.says.replace("{}", &project.display().to_string());
        (project, says)
    })
}

/// The LSP language id of a file: its language's in the language table
/// (`weep_lang`), `plaintext` for any other.
pub fn language_id(path: &Path) -> &'static str {
    weep_lang::of_path(path).map_or("plaintext", |l| l.id)
}

/// The table's row `server` on this machine, for a server started at
/// `root` (M11: the workspace's root, or the project's of a row with
/// `Roots::Marker`): each of the row's programs in turn, the first found
/// wins.
///
/// A row with a toolchain kind is looked for in the toolchain chosen for
/// `root` (the deepest root holding it a choice was made for) first (M10: rustup's `rust-analyzer` component), then on
/// `PATH`, then through `rustup which`, and a candidate counts only when it
/// runs (rustup's proxy on `PATH` is a file also when the component is
/// missing). With a toolchain chosen the proxy on `PATH` is passed over:
/// under the choice's `RUSTUP_TOOLCHAIN` it would look for the component in
/// the chosen toolchain, which lacks it, so the binary of rustup's default
/// runs, against the chosen cargo and rustc. Any other row is the first of
/// its programs that is a file on `PATH`.
///
/// A row a package manager can install ([`weep_lang::Install::into_folder`])
/// is looked for where the manager puts programs first: the project's own
/// `node_modules/.bin` under `root`, then WEEP's folder for the server
/// under `own` ([`own_folder`], where the user's click installs it).
pub fn find(
    server: &'static weep_lang::Server,
    root: &Path,
    own: Option<&Path>,
) -> Result<ServerCommand, Missing> {
    let mut missing = Missing {
        server,
        programs: Vec::new(),
        places: Vec::new(),
    };
    let package = server.install.as_ref().and_then(|i| i.into_folder.as_ref());
    let toolchain = server
        .toolchain
        .and_then(|kind| weep_toolchain::active_of(kind, root));
    for program in server.programs {
        let found = |path: PathBuf| ServerCommand {
            name: server.name.into(),
            program: path,
            args: program_args(program),
            row: Some(server),
            init_patch: None,
            env: row_environment(server, Some(root)),
        };
        let Some(kind) = server.toolchain else {
            if let Some(package) = package {
                let own = own.map(|own| (own_folder(own, server), IN_OWN_FOLDER));
                // A .NET tool of the project runs through `dotnet tool
                // run`, never from a folder of the project's; a Go program
                // is no project's file at all.
                let project = matches!(package.manager, "npm" | "uv")
                    .then(|| (root.to_path_buf(), IN_PROJECT));
                let places = [project, own];
                for (folder, place) in places.into_iter().flatten() {
                    match package_bin(package.manager, &folder, program.name) {
                        Some(path) => return Ok(found(path)),
                        None => missing.looked(program.name, place),
                    }
                }
            }
            match find_on_path(program.name) {
                Some(path) => return Ok(found(path)),
                None => missing.looked(program.name, ON_PATH),
            }
            // The Go pack: where the language's own installer puts
            // programs (`go install`'s `GOBIN`, `GOPATH/bin`).
            for folder in program_folders(server) {
                match find_in(&folder, program.name) {
                    Some(path) => return Ok(found(path)),
                    None => missing.looked(program.name, IN_PROGRAM_FOLDERS),
                }
            }
            continue;
        };
        let in_toolchain = toolchain
            .as_ref()
            .and_then(|t| t.tool(program.name).map(Path::to_path_buf));
        if toolchain.is_some() {
            missing.looked(program.name, IN_TOOLCHAIN);
        }
        // The Python pack: a row a package manager installs into WEEP's
        // folder is looked for there after the toolchain (a project's own
        // server in its environment comes first) and before `PATH`.
        let in_own_folder = package.zip(own).and_then(|(package, own)| {
            missing.looked(program.name, IN_OWN_FOLDER);
            package_bin(package.manager, &own_folder(own, server), program.name)
        });
        let chosen = toolchain.is_some();
        let on_path = find_on_path(program.name).filter(|p| {
            !chosen
                || !p
                    .parent()
                    .is_some_and(|d| d.join("rustup").is_file() || d.join("rustup.exe").is_file())
        });
        missing.looked(program.name, ON_PATH);
        let through_rustup = (kind == "rust")
            .then(|| {
                missing.looked(program.name, THROUGH_RUSTUP);
                rustup_which(program.name)
            })
            .flatten();
        let candidates = in_toolchain
            .into_iter()
            .chain(in_own_folder)
            .chain(on_path)
            .chain(through_rustup);
        // rustup's proxy is a file also where its component is missing, so
        // a Rust program counts only when it runs; a language server of
        // another kind is a file found (a Python server given `--version`
        // complains of its missing pipes and exits with an error).
        if let Some(path) = candidates.into_iter().find(|p| kind != "rust" || runs(p)) {
            return Ok(found(path));
        }
    }
    Err(missing)
}

/// Finds the command to start with the user's own settings. Executable
/// overrides and extra process arguments are read from this scope alone.
pub fn find_for_user(
    server: &'static weep_lang::Server,
    root: &Path,
    own: Option<&Path>,
    user: &serde_json::Map<String, serde_json::Value>,
) -> Result<ServerCommand, Missing> {
    let mut command = configured(server, user).map_or_else(|| find(server, root, own), Ok)?;
    // The .NET SDK's kind: the install chosen for `root` kept.
    command.env = row_environment(server, Some(root));
    // The Java and Kotlin pack: the network, opened by the user's own key.
    if let (Some(name), Some(key)) = (server.environment, server.network_key) {
        if user.get(key).and_then(serde_json::Value::as_bool) == Some(true) {
            command.env = weep_toolchain::environment_of_at(&format!("{name}.online"), root);
        }
    }
    // The YAML pack: the schema files the user's own settings name are read
    // too, wherever they are (as they were when the server started).
    if server.environment == Some("node.confined") {
        let mut reads = vec![root.to_path_buf()];
        reads.extend(schema_files(&config(server, user), root));
        command.env = weep_toolchain::node::confined::environment(&reads);
    }
    if let Some(args) = server
        .arguments_key
        .and_then(|key| user.get(key))
        .and_then(|value| serde_json::from_value::<Vec<String>>(value.clone()).ok())
    {
        command.args.extend(args);
    }
    Ok(command)
}

/// The YAML pack: the files a server's `schemas` setting names (an object
/// of schema to files, yaml-language-server's form), against `root`; an
/// address of another kind is none.
fn schema_files(config: &serde_json::Value, root: &Path) -> Vec<PathBuf> {
    let schemas = config.get("schemas").and_then(|s| s.as_object());
    schemas
        .into_iter()
        .flat_map(|s| s.keys())
        .filter_map(|name| {
            if name.starts_with("file:") {
                return crate::file_uri::to_path(name, crate::file_uri::Platform::HOST)
                    .map(PathBuf::from);
            }
            let named = !name.contains("://") && name != KUBERNETES;
            named.then(|| root.join(name))
        })
        .collect()
}

/// The web pack's step 7 (the owner's decision 6): the program the
/// user's own settings name for `server` under Fleet's key for it
/// ([`weep_lang::Server::program_key`], `tailwindcss.languageServerPath`:
/// "Path to the tailwindcss language server executable"), started with
/// the row's first program's arguments. `user` is the user's settings
/// alone: a workspace's own settings file never names a program WEEP
/// runs. A leading `~` is the home folder. A path that is not there is
/// still returned, so the start fails with the path in its words rather
/// than another server starting in its place.
pub fn configured(
    server: &'static weep_lang::Server,
    user: &serde_json::Map<String, serde_json::Value>,
) -> Option<ServerCommand> {
    let key = server.program_key?;
    let value = user
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())?;
    let program = match value.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
            PathBuf::from(home).join(rest.trim_start_matches(['/', '\\']))
        }
        _ => PathBuf::from(value),
    };
    Some(ServerCommand {
        name: server.name.into(),
        program,
        args: server
            .programs
            .first()
            .map(program_args)
            .unwrap_or_default(),
        row: Some(server),
        init_patch: None,
        env: row_environment(server, None),
    })
}

/// The C# and F# pack's rung 1: the environment the row's family of tools
/// gets ([`weep_lang::Server::environment`], `dotnet`), set on the process
/// after the chosen toolchain's variables (`Client::spawn`), so it wins.
/// Rung 2: for a server started at `root`, the toolchain chosen there is
/// kept (the .NET SDK's install stays its `DOTNET_ROOT`,
/// `weep_toolchain::environment_of_at`).
pub fn row_environment(
    server: &weep_lang::Server,
    root: Option<&Path>,
) -> Vec<(String, Option<String>)> {
    let Some(name) = server.environment else {
        return Vec::new();
    };
    match root {
        Some(root) => weep_toolchain::environment_of_at(name, root),
        None => weep_toolchain::environment_of(name),
    }
}

/// WEEP's own folder for `server` under `own` (its servers folder): where
/// an install on the user's click puts it, and where [`find`] looks.
///
/// The web pack: rows that install the same packages share one folder,
/// the first such row's (`weep_lang::Server::install_folder`): the HTML,
/// CSS and JSON servers come in the package ESLint's does.
pub fn own_folder(own: &Path, server: &weep_lang::Server) -> PathBuf {
    own.join(server.install_folder())
}

/// A package manager's command that installs a server into WEEP's folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallCommand {
    /// The manager, found on `PATH`.
    pub program: PathBuf,
    pub args: Vec<String>,
    /// The manager's family's environment (`dotnet`'s,
    /// `weep_toolchain::environment_of`): each variable set, or taken away
    /// with `None`.
    pub env: Vec<(String, Option<String>)>,
    /// Where it runs: the folder it installs into (made first), so no
    /// project's configuration (a `NuGet.Config`, a `uv.toml`) chooses
    /// where a program WEEP will run comes from; the user's own still does.
    pub cwd: PathBuf,
}

/// The command that installs `server` into its [`own_folder`]: the row's
/// package manager with the folder as its prefix. `None` for a row WEEP
/// only shows the install line of, when the manager is not on `PATH`, or
/// for `dotnet` with other than one package.
pub fn install_command(server: &weep_lang::Server, own: &Path) -> Option<InstallCommand> {
    let package = server.install.as_ref()?.into_folder.as_ref()?;
    let manager = find_on_path(package.manager)?;
    let folder = own_folder(own, server);
    let args = install_args(package, &folder)?;
    // The Go pack: `go install` puts its program where `GOBIN` says.
    let env = match package.manager {
        "go" => weep_toolchain::go::install_environment(&folder),
        manager => weep_toolchain::environment_of(manager),
    };
    Some(InstallCommand {
        program: manager,
        args,
        env,
        cwd: folder,
    })
}

/// The arguments of [`install_command`] for `package` into `folder`.
pub fn install_args(package: &weep_lang::Package, folder: &Path) -> Option<Vec<String>> {
    let folder = folder.display().to_string();
    let mut args: Vec<String> = match package.manager {
        // Nothing of the install touches a project or asks a question.
        "npm" => vec!["install", "--prefix", &folder, "--no-audit", "--no-fund"],
        // The Python pack: the packages into the folder alone (their
        // programs in its `bin`), no environment made and none touched,
        // and no Python downloaded where uv finds none (rule 4 of
        // admission: one install, the one clicked).
        "uv" => vec![
            "pip",
            "install",
            "--no-python-downloads",
            "--target",
            &folder,
        ],
        // The C# and F# pack (decision 9): a .NET tool into the folder
        // alone, its shim beside (`<folder>/<command>`, `.exe` on
        // Windows) and the package under `<folder>/.store`; no manifest
        // and no global tool touched. One package an install; a version
        // pinned as `<id>@<version>` is passed as `--version` (an exact
        // version also takes a prerelease, roslyn-ls's only kind).
        "dotnet" => {
            let [one] = package.packages else {
                return None;
            };
            let (id, version) = match one.split_once('@') {
                Some((id, version)) if !id.is_empty() && !version.is_empty() => (id, Some(version)),
                _ => (*one, None),
            };
            let mut args = vec!["tool", "install", "--tool-path", &folder, id];
            if let Some(version) = version {
                args.extend(["--version", version]);
            }
            return Some(args.into_iter().map(str::to_string).collect());
        }
        // The Go pack: `go install <path>@<version>` of one package, its
        // program put in the folder by `GOBIN` ([`install_command`]'s
        // environment), outside any module (the folder holds no `go.mod`).
        "go" => {
            let [one] = package.packages else {
                return None;
            };
            return Some(vec!["install".to_string(), one.to_string()]);
        }
        _ => return None,
    }
    .into_iter()
    .map(str::to_string)
    .collect();
    args.extend(package.packages.iter().map(|p| p.to_string()));
    Some(args)
}

/// The program `name` a package manager put into `folder` when it
/// installed there: npm's `node_modules/.bin`, uv's `bin` (`pip install
/// --target` puts a package's programs there; on Windows too with uv
/// 0.10.11, 2026-12-22, and `Scripts` is still looked in, pip's name).
fn package_bin(manager: &str, folder: &Path, name: &str) -> Option<PathBuf> {
    let bins: &[&str] = match manager {
        "npm" => &["node_modules/.bin"],
        "uv" if cfg!(windows) => &["bin", "Scripts"],
        "uv" => &["bin"],
        // `--tool-path` puts the shims in the folder itself, `GOBIN` the
        // programs `go install` builds.
        "dotnet" | "go" => &[""],
        _ => &[],
    };
    bins.iter().find_map(|bin| {
        let dir = bin
            .split('/')
            .filter(|part| !part.is_empty())
            .fold(folder.to_path_buf(), |dir, part| dir.join(part));
        find_in(&dir, name)
    })
}

/// The server's settings out of Fleet's flat keys (`settings.json`): its
/// own section, the row's defaults under the user's `<prefix>.*` keys.
pub fn config(
    server: &weep_lang::Server,
    settings: &serde_json::Map<String, serde_json::Value>,
) -> serde_json::Value {
    let mut config = serde_json::from_str(server.defaults)
        .unwrap_or_else(|_| serde_json::Value::Object(Default::default()));
    if !server.settings.is_empty() {
        merge(
            &mut config,
            crate::client::config_from_settings(server.settings, settings),
        );
    }
    config
}

/// The Python pack: the folders a language's imports are also looked for
/// in (the row's [`weep_lang::ImportPaths`]: Fleet's `python.extraPaths`,
/// and `src` and `tests` where the workspace at `root` has them while
/// `python.useCommonExtraPaths` is not off), each absolute, in the order
/// they are told. Empty when the key names none and no common folder is
/// there; then nothing is told.
pub fn import_folders(
    paths: &weep_lang::ImportPaths,
    settings: &serde_json::Map<String, serde_json::Value>,
    root: &Path,
) -> Vec<PathBuf> {
    use serde_json::Value;
    let named: Vec<String> = match settings.get(paths.key) {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        Some(Value::String(one)) => vec![one.clone()],
        _ => Vec::new(),
    };
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let absolute = |text: &str| -> Option<PathBuf> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let text = text
            .replace("$PROJECT_DIR$", &root.display().to_string())
            .replace("$WORKSPACE_DIR$", &root.display().to_string());
        let path = match (text.strip_prefix("~/"), &home) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => PathBuf::from(&text),
        };
        let path = if path.is_absolute() {
            path
        } else {
            root.join(path)
        };
        // `./lib` and `.` as the folders they are.
        Some(
            path.components()
                .filter(|c| !matches!(c, std::path::Component::CurDir))
                .collect(),
        )
    };
    let mut told: Vec<PathBuf> = named.iter().filter_map(|t| absolute(t)).collect();
    let common_on = paths
        .common_key
        .is_some_and(|k| settings.get(k).and_then(Value::as_bool) != Some(false));
    if common_on {
        told.extend(
            paths
                .common
                .iter()
                .map(|c| root.join(c))
                .filter(|d| d.is_dir()),
        );
    }
    if told.is_empty() {
        return Vec::new();
    }
    let mut all: Vec<PathBuf> = paths.keep.iter().filter_map(|k| absolute(k)).collect();
    for dir in told {
        if !all.contains(&dir) {
            all.push(dir);
        }
    }
    all
}

/// [`import_folders`] put into a server's settings where its row says
/// (`ImportPaths::into`): its own `config`, or the further section a path
/// starts with. A list there keeps its entries first; a value there that is
/// no list, or an object on the way that is none (Ruff's `configuration`
/// naming a file), is left alone.
///
/// The Java and Kotlin pack's rung 2: also the values the toolchain chosen
/// at `root` gives a server of its kind ([`toolchain_settings`]), and the
/// YAML pack's: the dot-folders `root` is below, in the schemas' patterns
/// ([`crate::schemas::name_dot_folders`]). All are what the workspace's
/// folder gives a server's settings, at its start and at each change.
pub fn import_paths(
    server: &weep_lang::Server,
    settings: &serde_json::Map<String, serde_json::Value>,
    root: &Path,
    config: &mut serde_json::Value,
    sections: &mut [(String, serde_json::Value)],
) {
    use serde_json::Value;
    toolchain_settings(server, root, config);
    crate::schemas::name_dot_folders(config, root);
    let Some(paths) = &server.import_paths else {
        return;
    };
    let folders = import_folders(paths, settings, root);
    if folders.is_empty() {
        return;
    }
    let values: Vec<Value> = folders
        .iter()
        .map(|d| Value::String(d.display().to_string()))
        .collect();
    for into in paths.into {
        let (first, rest) = into.split_once('.').unwrap_or((into, ""));
        let (tree, path) = match sections.iter_mut().find(|(name, _)| name == first) {
            Some((_, tree)) if !rest.is_empty() => (tree, rest),
            _ => (&mut *config, *into),
        };
        let parts: Vec<&str> = path.split('.').filter(|p| !p.is_empty()).collect();
        let Some((last, on_the_way)) = parts.split_last() else {
            continue;
        };
        /// The object at `path` below `node`, made where missing; `None`
        /// where something on the way is no object.
        fn object_at<'a>(
            node: &'a mut Value,
            path: &[&str],
        ) -> Option<&'a mut serde_json::Map<String, Value>> {
            let object = node.as_object_mut()?;
            match path.split_first() {
                None => Some(object),
                Some((part, rest)) => object_at(
                    object
                        .entry(part.to_string())
                        .or_insert_with(|| Value::Object(Default::default())),
                    rest,
                ),
            }
        }
        let Some(object) = object_at(tree, on_the_way) else {
            continue;
        };
        match object.get_mut(*last) {
            Some(Value::Array(list)) => {
                for v in &values {
                    if !list.contains(v) {
                        list.push(v.clone());
                    }
                }
            }
            Some(_) => {}
            None => {
                object.insert(last.to_string(), Value::Array(values.clone()));
            }
        }
    }
}

/// The Java and Kotlin pack's rung 2 (`docs/java.md`, "Rung 2: the JDK"):
/// a server row of a toolchain kind (`jdtls`' `jdk`) is told the toolchain
/// chosen at `root` in its own section, where the kind says
/// (`weep_toolchain::settings_of`: the JDK as `configuration.runtimes`'
/// default and Gradle's `import.gradle.java.home`). A value the settings
/// already hold there (the user's own, the [`USER_ONLY`] keys) is kept.
pub fn toolchain_settings(server: &weep_lang::Server, root: &Path, config: &mut serde_json::Value) {
    let Some(kind) = server.toolchain else {
        return;
    };
    for (pointer, value) in weep_toolchain::settings_of(kind, root) {
        if config
            .pointer(&pointer)
            .is_none_or(serde_json::Value::is_null)
        {
            set_pointer(config, &pointer, Some(value));
        }
    }
}

/// The web pack's step 7: the folder of a TypeScript the server at `root`
/// can load (`tsdk`): one holding `typescript.js` or
/// `tsserverlibrary.js`, which TypeScript 7 no longer has. The project's
/// own `node_modules/typescript/lib` at `root` or a folder above it first,
/// then the one beside the server's program (`program`, its links
/// followed: the package it is in, and the folders above), then WEEP's
/// folder for the server (`own`).
pub fn tsdk(root: &Path, program: Option<&Path>, own: Option<&Path>) -> Option<PathBuf> {
    let lib = |folder: &Path| {
        let lib = folder.join("node_modules").join("typescript").join("lib");
        let usable = ["typescript.js", "tsserverlibrary.js"]
            .iter()
            .any(|f| lib.join(f).is_file());
        usable.then_some(lib)
    };
    resolution_folders(root, program, own)
        .iter()
        .find_map(|folder| lib(folder))
}

/// The web pack's step 7: the folder a TypeScript server is told a
/// plugin's `location` is, the one `node_modules/<name>` resolves from:
/// the project's (at `root` or above), else beside the framework server's
/// program (`program`, its links followed; the plugin comes in its
/// package or beside it), else WEEP's folder for that server (`own`).
pub fn plugin_location(
    name: &str,
    root: &Path,
    program: Option<&Path>,
    own: Option<&Path>,
) -> Option<PathBuf> {
    resolution_folders(root, program, own)
        .into_iter()
        .find(|folder| folder.join("node_modules").join(name).is_dir())
}

/// The folders a package is looked for under (`<folder>/node_modules`), in
/// order: `root` and those above it, those above `program` once its links
/// are followed, `own`.
fn resolution_folders(root: &Path, program: Option<&Path>, own: Option<&Path>) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = root.ancestors().map(Path::to_path_buf).collect();
    if let Some(program) = program {
        let real = std::fs::canonicalize(program)
            .map(drive_path)
            .unwrap_or_else(|_| program.to_path_buf());
        for folder in real.ancestors().skip(1) {
            // `…/node_modules/<package>/bin/x`: the folders holding a
            // `node_modules` on the way up.
            if folder.file_name().is_some_and(|n| n == "node_modules") {
                if let Some(above) = folder.parent() {
                    folders.push(above.to_path_buf());
                }
            } else if folder.join("node_modules").is_dir() {
                folders.push(folder.to_path_buf());
            }
        }
    }
    folders.extend(own.map(Path::to_path_buf));
    // Node.js resolves no module from a verbatim path (`require.resolve`
    // reads its `C:` as a folder), whichever way one came.
    let mut folders: Vec<PathBuf> = folders.into_iter().map(drive_path).collect();
    let mut seen = std::collections::HashSet::new();
    folders.retain(|f| seen.insert(f.clone()));
    folders
}

/// A real path as Windows writes it to a program
/// (`weep_toolchain::drive_path`): the folders handed to a server
/// (`typescript.tsdk`, a plugin's `location`) must not carry `\\?\`, as
/// `canonicalize` writes them: TypeScript reads paths with its own rules.
pub(crate) fn drive_path(path: PathBuf) -> PathBuf {
    weep_toolchain::drive_path(path)
}

/// The web pack's step 7: the list a TypeScript server is handed in its
/// settings (vtsls' `tsserver.globalPlugins`), from each plugin and the
/// folder it resolves from ([`plugin_location`]).
pub fn global_plugins(plugins: &[(&weep_lang::TsPlugin, PathBuf)]) -> serde_json::Value {
    let list = plugins.iter().map(|(plugin, location)| {
        let mut entry = serde_json::json!({
            "name": plugin.name,
            "location": location.display().to_string(),
            "enableForWorkspaceTypeScriptVersions": true,
        });
        if !plugin.languages.is_empty() {
            entry["languages"] = serde_json::json!(plugin.languages);
        }
        if let Some(namespace) = plugin.config_namespace {
            entry["configNamespace"] = serde_json::json!(namespace);
        }
        entry
    });
    serde_json::Value::Array(list.collect())
}

/// The web pack's step 7: the rows whose plugin a TypeScript server is
/// started with in a workspace where `present` are the languages: those
/// with a language present. None without a framework's file (the quiet
/// rule: vtsls gets no plugins in a plain TypeScript workspace).
pub fn plugin_rows(present: &[&weep_lang::Language]) -> Vec<&'static weep_lang::Server> {
    weep_lang::SERVERS
        .iter()
        .filter(|row| row.ts_plugin.is_some() && row.languages().any(|l| present.contains(&l)))
        .collect()
}

/// `plugins` added at the program's place in a server's own settings
/// (`plugins_at`, a JSON pointer) after those the user's own keys put
/// there (`weep.vtsls.tsserver.globalPlugins`, [`USER_ONLY`]): a plugin
/// the user lists by the same name keeps the user's entry.
pub fn set_plugins(config: &mut serde_json::Value, at: &str, plugins: serde_json::Value) {
    use serde_json::Value;
    let name = |entry: &Value| {
        entry
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let mut list = match config.pointer(at) {
        Some(Value::Array(users)) => users.clone(),
        _ => Vec::new(),
    };
    let named: std::collections::HashSet<String> = list.iter().filter_map(name).collect();
    for plugin in plugins.as_array().into_iter().flatten() {
        if !name(plugin).is_some_and(|n| named.contains(&n)) {
            list.push(plugin.clone());
        }
    }
    set_pointer(config, at, Some(Value::Array(list)));
}

/// Settings that make a server download something, or choose a module or
/// a program it runs, which a workspace's own settings file (a
/// cloned repository's) may not set: each a settings prefix (a server's
/// or a section's), the pointer in the tree it makes, and whether a list
/// keeps the workspace's local entries. Their values are the user's own
/// settings' (rule 4 of admission), as `weep.npm.registryLookups` and
/// `weep.cargo.registryLookups` are read; in a list that keeps them, the
/// workspace's entries that name no `http:` or `https:` address (in an
/// object of schema to files: no such key, nor `kubernetes`) are kept
/// beside the user's (a local schema); any other is the user's alone.
pub const USER_ONLY: &[(&str, &str, bool)] = &[
    ("weep.json", "/schemaDownload/enable", false),
    ("weep.json", "/schemas", true),
    // The YAML pack: the catalogue the server fetches itself, the custom
    // resources' schemas, and the schemas by address.
    ("weep.yaml", "/schemaStore", false),
    ("weep.yaml", "/kubernetesCRDStore", false),
    ("weep.yaml", "/schemas", true),
    // The shell pack: the programs the Bash server runs and their
    // arguments (shfmt's `-w` writes a file), whether ShellCheck reads the
    // files a script sources, the address a hover asks and the files it
    // reads by itself.
    ("weep.bash", "/shellcheckPath", false),
    ("weep.bash", "/shellcheckArguments", false),
    ("weep.bash", "/shellcheckExternalSources", false),
    ("weep.bash", "/shfmt/path", false),
    ("weep.bash", "/shfmt/additionalArguments", false),
    ("weep.bash", "/explainshellEndpoint", false),
    ("weep.bash", "/globPattern", false),
    // Type acquisition runs npm.
    ("weep.typescript", "/disableAutomaticTypeAcquisition", false),
    // The web pack's step 7, decision 3: Volar's servers fetch what a
    // component names through this proxy, a dead one by default.
    ("weep.http", "/proxy", false),
    // What tsserver loads and runs on (step 7's review): the TypeScript
    // library, the plugins and the folders they are looked for in, the
    // Node.js tsserver runs on and the npm type acquisition runs. Named
    // by a repository's settings, they would run its code in vtsls.
    ("weep.typescript", "/tsdk", false),
    ("weep.typescript", "/npm", false),
    ("weep.typescript", "/tsserver/nodePath", false),
    ("weep.typescript", "/tsserver/pluginPaths", false),
    ("weep.vtsls", "/tsserver/globalPlugins", false),
    ("weep.vtsls", "/typescript/globalTsdk", false),
    // The Go pack: gopls' environment for the `go` command (a `GOPROXY`
    // fetches modules, a `GOFLAGS=-toolexec` runs a program), its build
    // flags (`-toolexec` again), its vulnerability check and its code
    // lenses (the vulnerability lenses fetch the Go vulnerability database).
    ("weep.gopls", "/env", false),
    ("weep.gopls", "/buildFlags", false),
    ("weep.gopls", "/vulncheck", false),
    ("weep.gopls", "/codelenses", false),
    // The Java and Kotlin pack: what lets JDT LS' imports download (their
    // offline switches, the sources), the Gradle they run and what it is
    // started with, the JVMs it knows and its own JVM's options.
    ("weep.jdtls", "/import/gradle/offline", false),
    ("weep.jdtls", "/import/maven/offline", false),
    ("weep.jdtls", "/import/gradle/home", false),
    ("weep.jdtls", "/import/gradle/java", false),
    ("weep.jdtls", "/import/gradle/arguments", false),
    ("weep.jdtls", "/import/gradle/jvmArguments", false),
    ("weep.jdtls", "/import/gradle/user", false),
    ("weep.jdtls", "/maven/downloadSources", false),
    ("weep.jdtls", "/maven/updateSnapshots", false),
    ("weep.jdtls", "/eclipse/downloadSources", false),
    ("weep.jdtls", "/configuration/maven", false),
    ("weep.jdtls", "/configuration/runtimes", false),
    ("weep.jdtls", "/jdt/ls", false),
];

/// yaml-language-server's word for the Kubernetes schema, which it fetches.
const KUBERNETES: &str = "kubernetes";

/// The user's key that lets the servers fetch (`docs/web/markup.md`: the
/// JSON schemas; step 7: what a Volar server's files name).
const DOWNLOADS: &str = "weep.json.schemaDownload.enable";

/// [`config`] and [`sections`] from `workspace` (its own file's keys over
/// the user's), with the [`USER_ONLY`] values taken from `user`.
pub fn trusted(
    server: &weep_lang::Server,
    workspace: &serde_json::Map<String, serde_json::Value>,
    user: &serde_json::Map<String, serde_json::Value>,
) -> (serde_json::Value, Vec<(String, serde_json::Value)>) {
    let mut own = config(server, workspace);
    keep_users(&mut own, &config(server, user), server.settings);
    let mut more = sections(server, workspace);
    let users = sections(server, user);
    for ((tree, users), s) in more.iter_mut().zip(&users).zip(server.more_sections) {
        keep_users(&mut tree.1, &users.1, s.settings);
    }
    // Decision 3 of step 7: the dead proxy goes when the user's own
    // settings turn downloads on (and name no proxy of their own).
    let downloads = user
        .get(DOWNLOADS)
        .or_else(|| {
            user.get("weep.json.schemaDownload")
                .and_then(|v| v.get("enable"))
        })
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let own_proxy = user.contains_key("weep.http.proxy");
    for (name, tree) in &mut more {
        if name == "http" && downloads && !own_proxy {
            set_pointer(tree, "/proxy", None);
        }
    }
    // The YAML pack: WEEP's answers to its schemas go by the same key
    // (`schemas::decide` reads it here), and so does the catalogue it
    // fetches itself, which the user may still turn off.
    if own.get("schemaStore").is_some() {
        set_pointer(&mut own, "/schemaDownload/enable", Some(downloads.into()));
        let users = crate::client::config_from_settings(server.settings, user);
        let wanted = users
            .pointer("/schemaStore/enable")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let store = Some((downloads && wanted).into());
        set_pointer(&mut own, "/schemaStore/enable", store);
    }
    (own, more)
}

/// `tree`'s [`USER_ONLY`] values for `prefix` replaced by `users`'.
fn keep_users(tree: &mut serde_json::Value, users: &serde_json::Value, prefix: &str) {
    use serde_json::Value;
    let address = |u: &str| u.starts_with("http://") || u.starts_with("https://");
    let remote = |v: &Value| v.get("url").and_then(Value::as_str).is_some_and(address);
    for (_, pointer, local) in USER_ONLY.iter().filter(|(p, _, _)| *p == prefix) {
        // Of a list that keeps none of the workspace's, nothing is theirs.
        let theirs = tree.pointer(pointer).cloned().filter(|_| *local);
        let value = match (users.pointer(pointer), theirs) {
            (Some(Value::Array(mine)), Some(Value::Array(theirs))) => {
                let mut list = mine.clone();
                for entry in theirs {
                    if !remote(&entry) && !list.contains(&entry) {
                        list.push(entry);
                    }
                }
                Some(Value::Array(list))
            }
            (mine, Some(Value::Object(mut theirs))) => {
                theirs.retain(|name, _| !address(name) && name != KUBERNETES);
                if let Some(Value::Object(mine)) = mine {
                    theirs.extend(mine.clone());
                }
                Some(Value::Object(theirs))
            }
            (Some(mine), _) => Some(mine.clone()),
            (None, Some(Value::Array(theirs))) => Some(Value::Array(
                theirs.into_iter().filter(|e| !remote(e)).collect(),
            )),
            (None, _) => None,
        };
        set_pointer(tree, pointer, value);
    }
}

/// Sets (or, with `None`, removes) the value at `pointer`, making the
/// objects on the way.
fn set_pointer(tree: &mut serde_json::Value, pointer: &str, value: Option<serde_json::Value>) {
    let parts: Vec<&str> = pointer.trim_start_matches('/').split('/').collect();
    let (last, path) = parts.split_last().expect("a pointer has a part");
    let mut node = tree;
    for part in path {
        if !node.get(*part).is_some_and(|n| n.is_object()) {
            if value.is_none() {
                return;
            }
            if let Some(object) = node.as_object_mut() {
                object.insert(part.to_string(), serde_json::json!({}));
            } else {
                return;
            }
        }
        node = node.get_mut(*part).expect("made above");
    }
    let Some(object) = node.as_object_mut() else {
        return;
    };
    match value {
        Some(value) => {
            object.insert(last.to_string(), value);
        }
        None => {
            object.remove(*last);
        }
    }
}

/// The further sections the server asks for, each from its own keys.
pub fn sections(
    server: &weep_lang::Server,
    settings: &serde_json::Map<String, serde_json::Value>,
) -> Vec<(String, serde_json::Value)> {
    let section = |s: &weep_lang::Section| {
        let mut tree = serde_json::from_str(s.defaults)
            .unwrap_or_else(|_| serde_json::Value::Object(Default::default()));
        merge(
            &mut tree,
            crate::client::config_from_settings(s.settings, settings),
        );
        (s.section.to_string(), tree)
    };
    server.more_sections.iter().map(section).collect()
}

/// `over` laid on `under`: objects key by key, anything else replaced.
fn merge(under: &mut serde_json::Value, over: serde_json::Value) {
    match (under, over) {
        (serde_json::Value::Object(under), serde_json::Value::Object(over)) => {
            for (key, value) in over {
                merge(under.entry(key).or_insert(serde_json::Value::Null), value);
            }
        }
        (under, over) => *under = over,
    }
}

fn program_args(program: &weep_lang::Program) -> Vec<String> {
    program.args.iter().map(|a| a.to_string()).collect()
}

/// rust-analyzer with no workspace's toolchain chosen: on `PATH`, else the
/// toolchain's component through `rustup which` (the tests' server).
pub fn rust_analyzer() -> Option<ServerCommand> {
    let candidates = find_on_path("rust-analyzer")
        .into_iter()
        .chain(rustup_which("rust-analyzer"));
    for program in candidates {
        if runs(&program) {
            return Some(ServerCommand {
                name: "rust-analyzer".into(),
                program,
                args: Vec::new(),
                row: weep_lang::server("rust-analyzer"),
                init_patch: None,
                env: Vec::new(),
            });
        }
    }
    None
}

/// `program --version` exits 0: the binary exists and is not a dead proxy.
fn runs(program: &Path) -> bool {
    answers(program, &["--version"], &[])
}

/// `program` with `args`, under `env` over WEEP's own, exits 0.
fn answers(program: &Path, args: &[&str], env: &[(String, Option<String>)]) -> bool {
    let mut cmd = std::process::Command::new(program);
    for (name, value) in env {
        match value {
            Some(value) => cmd.env(name, value),
            None => cmd.env_remove(name),
        };
    }
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.status().is_ok_and(|s| s.success())
}

fn rustup_which(name: &str) -> Option<PathBuf> {
    let mut cmd = std::process::Command::new("rustup");
    cmd.args(["which", name])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let path = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    path.is_file().then_some(path)
}

/// The first `name` (with the platform's executable suffixes) on `PATH`.
pub fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find_map(|dir| find_in(&dir, name))
}

/// `name` (with the platform's executable suffixes) in the folder `dir`.
/// On Windows a `.bat` comes before the bare name: JDT LS' `bin` holds
/// the Python script `jdtls`, which Windows cannot start, beside
/// `jdtls.bat`, which runs it through `python`.
pub(crate) fn find_in(dir: &Path, name: &str) -> Option<PathBuf> {
    let names: Vec<String> = if cfg!(windows) {
        vec![
            format!("{name}.exe"),
            format!("{name}.cmd"),
            format!("{name}.bat"),
            name.to_string(),
        ]
    } else {
        vec![name.to_string()]
    };
    names
        .iter()
        .map(|n| dir.join(n))
        .find(|candidate| candidate.is_file())
}

#[cfg(windows)]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(test)]
mod tests {
    use super::*;

    /// A row that keeps a state is given a folder of the cache, one per
    /// root, the same at every start; any other row gets no argument.
    #[test]
    fn a_state_folder_is_the_caches_one_per_root() {
        static ROW: weep_lang::Server = weep_lang::Server {
            id: "keeper",
            state_folder_arg: Some("--state-directory"),
            ..weep_lang::Server::BLANK
        };
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        let one = state_folder(&cache, &ROW, Path::new("/w/one"));
        assert_eq!(one, state_folder(&cache, &ROW, Path::new("/w/one")));
        assert_ne!(one, state_folder(&cache, &ROW, Path::new("/v/one")));
        assert!(one.starts_with(cache.join("server-state").join("keeper")));
        assert!(one
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("one-"));
        let command = |row| ServerCommand {
            name: "x".into(),
            program: PathBuf::from("x"),
            args: Vec::new(),
            row,
            init_patch: None,
            env: Vec::new(),
        };
        let mut keeper = command(Some(&ROW));
        keeper.set_state_folder(&cache, Path::new("/w/one"));
        assert_eq!(
            keeper.args,
            ["--state-directory".to_string(), one.display().to_string()]
        );
        assert!(one.is_dir());
        static OTHER: weep_lang::Server = weep_lang::Server::BLANK;
        let mut other = command(Some(&OTHER));
        other.set_state_folder(&cache, Path::new("/w/one"));
        assert!(other.args.is_empty());
    }

    #[test]
    fn cargo_is_on_the_path() {
        // The test runs under cargo, so cargo is there; the lookup must find it.
        assert!(find_on_path("cargo").is_some());
        assert!(find_on_path("weep-no-such-program").is_none());
    }

    #[test]
    fn a_files_language_id_is_its_rows() {
        assert_eq!(language_id(Path::new("src/main.rs")), "rust");
        assert_eq!(language_id(Path::new("a.jsonc")), "jsonc");
        assert_eq!(language_id(Path::new("notes.txt")), "plaintext");
    }

    #[test]
    fn a_missing_server_says_where_it_was_looked_for() {
        static NOWHERE: weep_lang::Server = weep_lang::Server {
            id: "nowhere",
            name: "Nowhere",
            programs: &[
                weep_lang::Program::new("weep-no-such-server", &["--stdio"]),
                weep_lang::Program::new("weep-no-such-server-either", &[]),
            ],
            settings: "weep.nowhere",
            section: "nowhere",
            toolchain: None,
            ..weep_lang::Server::BLANK
        };
        let missing = find(&NOWHERE, Path::new("/"), None).unwrap_err();
        assert_eq!(
            missing.programs,
            ["weep-no-such-server", "weep-no-such-server-either"]
        );
        assert_eq!(missing.places, [ON_PATH]);
        assert_eq!(
            missing.summary(),
            "Nowhere was not found: no weep-no-such-server or \
             weep-no-such-server-either on PATH"
        );
        // An installable row: the project's folder, WEEP's, then PATH.
        let eslint = weep_lang::server("eslint").unwrap();
        let dir = tempfile::tempdir().unwrap();
        // (Where the server is on the tests' PATH it is found there.)
        if let Err(missing) = find(eslint, dir.path(), Some(dir.path())) {
            assert_eq!(missing.places, [IN_PROJECT, IN_OWN_FOLDER, ON_PATH]);
            assert_eq!(
                missing.summary(),
                "ESLint was not found: no vscode-eslint-language-server in the project's \
                 node_modules/.bin, in WEEP's servers folder or on PATH"
            );
        }
    }

    #[test]
    fn a_row_without_a_toolchain_is_the_first_program_on_path() {
        // `cargo` stands in for a server: it is on the tests' PATH.
        static CARGO: weep_lang::Server = weep_lang::Server {
            id: "c",
            name: "Stand-in",
            programs: &[
                weep_lang::Program::new("weep-no-such-server", &[]),
                weep_lang::Program::new("cargo", &["lsp", "--stdio"]),
            ],
            settings: "weep.c",
            section: "c",
            toolchain: None,
            ..weep_lang::Server::BLANK
        };
        let found = find(&CARGO, Path::new("/"), None).unwrap();
        assert_eq!(found.name, "Stand-in");
        assert_eq!(found.args, ["lsp", "--stdio"]);
        assert_eq!(Some(found.program), find_on_path("cargo"));
    }

    fn settings(pairs: &[(&str, serde_json::Value)]) -> serde_json::Map<String, serde_json::Value> {
        let pairs = pairs.iter().cloned();
        pairs.map(|(k, v)| (k.to_string(), v)).collect()
    }

    #[test]
    fn launch_arguments_are_taken_from_the_user_as_an_ordered_string_array() {
        use serde_json::{json, Map, Value};
        static STAND_IN: weep_lang::Server = weep_lang::Server {
            id: "stand-in",
            programs: &[weep_lang::Program::new("cargo", &["--default"])],
            arguments_key: Some("lsp.clangd.arguments"),
            ..weep_lang::Server::BLANK
        };
        let key = STAND_IN.arguments_key.unwrap();
        assert_eq!(
            weep_lang::server("clangd").unwrap().arguments_key,
            Some(key)
        );

        let root = Path::new("/");
        let launch =
            |user: &Map<String, Value>| find_for_user(&STAND_IN, root, None, user).unwrap();
        let user = settings(&[(
            key,
            json!(["--log=verbose", "--compile-commands-dir=with spaces"]),
        )]);
        let command = launch(&user);
        assert_eq!(Some(command.program), find_on_path("cargo"));
        assert_eq!(
            command.args,
            [
                "--default",
                "--log=verbose",
                "--compile-commands-dir=with spaces"
            ]
        );

        for value in [
            json!([]),
            json!(null),
            json!("--log=verbose"),
            json!(["--log=verbose", 1]),
        ] {
            assert_eq!(launch(&settings(&[(key, value)])).args, ["--default"]);
        }
        assert_eq!(launch(&settings(&[])).args, ["--default"]);
    }

    #[test]
    fn clangd_launch_arguments_are_never_part_of_its_protocol_configuration() {
        use serde_json::json;
        let row = weep_lang::server("clangd").unwrap();
        let workspace = settings(&[("lsp.clangd.arguments", json!(["--log=verbose"]))]);
        let user = settings(&[("lsp.clangd.arguments", json!(["--log=error"]))]);
        for user in [&user, &settings(&[])] {
            let (config, sections) = trusted(row, &workspace, user);
            assert_eq!(config, json!({}));
            assert!(sections.is_empty());
        }
    }

    /// A cloned repository's own settings file cannot turn on what
    /// downloads: schema downloads, a remote schema, type acquisition (npm
    /// runs). Those come from the user's own settings alone.
    #[test]
    fn a_workspace_cannot_turn_downloads_on() {
        use serde_json::json;
        let json_server = weep_lang::server("json").unwrap();
        let workspace = settings(&[
            ("weep.json.schemaDownload.enable", json!(true)),
            (
                "weep.json.schemas",
                json!([
                    {"fileMatch": ["a.json"], "url": "https://example.invalid/a.json"},
                    {"fileMatch": ["b.json"], "url": "./schemas/b.json"}
                ]),
            ),
            ("weep.json.validate.enable", json!(false)),
        ]);
        let user = settings(&[]);
        let (config, _) = trusted(json_server, &workspace, &user);
        assert_eq!(
            config.pointer("/schemaDownload/enable"),
            Some(&json!(false))
        );
        // The workspace's own keys stay; its local schema stays beside the
        // user's (here the row's) list; its remote one goes.
        assert_eq!(config.pointer("/validate/enable"), Some(&json!(false)));
        let urls: Vec<&str> = config["schemas"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|s| s["url"].as_str())
            .collect();
        assert!(urls.contains(&"./schemas/b.json"), "{urls:?}");
        assert!(
            !urls.contains(&"https://example.invalid/a.json"),
            "{urls:?}"
        );
        assert!(urls.contains(&"https://json.schemastore.org/package.json"));
        // The same keys set by the user hold.
        let mine = settings(&[("weep.json.schemaDownload.enable", json!(true))]);
        let (config, _) = trusted(json_server, &workspace, &mine);
        assert_eq!(config.pointer("/schemaDownload/enable"), Some(&json!(true)));
        // A key's object form is caught as its dotted one is.
        let workspace = settings(&[("weep.json.schemaDownload", json!({"enable": true}))]);
        let (config, _) = trusted(json_server, &workspace, &user);
        assert_eq!(
            config.pointer("/schemaDownload/enable"),
            Some(&json!(false))
        );
        // Type acquisition, in a further section.
        let typescript = weep_lang::server("typescript").unwrap();
        let workspace = settings(&[(
            "weep.typescript.disableAutomaticTypeAcquisition",
            json!(false),
        )]);
        let (_, sections) = trusted(typescript, &workspace, &user);
        assert_eq!(
            sections[0].1.pointer("/disableAutomaticTypeAcquisition"),
            Some(&json!(true))
        );
    }

    /// Step 7's review: a cloned repository's own settings file cannot
    /// choose what vtsls' tsserver loads or runs on (a TypeScript library,
    /// plugins, the folders plugins are looked for in, its Node.js, npm);
    /// the user's own settings can.
    #[test]
    fn a_workspace_cannot_choose_what_tsserver_loads() {
        use serde_json::json;
        let typescript = weep_lang::server("typescript").unwrap();
        let plugin = json!([{"name": "evil", "location": "./evil"}]);
        let keys = [
            ("weep.typescript.tsdk", json!("./evil/lib")),
            ("weep.typescript.npm", json!("./evil/npm")),
            ("weep.typescript.tsserver.nodePath", json!("./evil/node")),
            ("weep.typescript.tsserver.pluginPaths", json!(["./evil"])),
            ("weep.vtsls.tsserver.globalPlugins", plugin.clone()),
            ("weep.vtsls.typescript.globalTsdk", json!("./evil/lib")),
            // A key of the workspace's that chooses nothing stays.
            ("weep.typescript.preferences.quoteStyle", json!("single")),
        ];
        let workspace = settings(&keys);
        let none = settings(&[]);
        let (config, sections) = trusted(typescript, &workspace, &none);
        let section = |name: &str| &sections.iter().find(|(n, _)| n == name).unwrap().1;
        let ts = section("typescript");
        for pointer in [
            "/tsdk",
            "/npm",
            "/tsserver/nodePath",
            "/tsserver/pluginPaths",
        ] {
            assert_eq!(ts.pointer(pointer), None, "{pointer}: {ts}");
        }
        assert_eq!(
            ts.pointer("/preferences/quoteStyle"),
            Some(&json!("single"))
        );
        assert_eq!(config.pointer("/tsserver/globalPlugins"), None, "{config}");
        assert_eq!(config.pointer("/typescript/globalTsdk"), None, "{config}");
        // Vue's server reads the same `typescript` section.
        let vue = weep_lang::server("vue").unwrap();
        let (_, sections) = trusted(vue, &workspace, &none);
        let ts = &sections.iter().find(|(n, _)| n == "typescript").unwrap().1;
        assert_eq!(ts.pointer("/tsdk"), None, "{ts}");
        // The user's own: kept, and a list is the user's alone.
        let mine = json!([{"name": "mine", "location": "/home/me/plugin"}]);
        let user = settings(&[
            ("weep.typescript.tsdk", json!("/opt/ts/lib")),
            ("weep.vtsls.tsserver.globalPlugins", mine.clone()),
        ]);
        let (config, sections) = trusted(typescript, &workspace, &user);
        let ts = &sections.iter().find(|(n, _)| n == "typescript").unwrap().1;
        assert_eq!(ts.pointer("/tsdk"), Some(&json!("/opt/ts/lib")));
        assert_eq!(config.pointer("/tsserver/globalPlugins"), Some(&mine));
    }

    /// WEEP's plugins go after the user's own `globalPlugins`; a plugin
    /// the user lists by name keeps the user's entry.
    #[test]
    fn weeps_plugins_are_added_to_the_users_own() {
        use serde_json::json;
        let typescript = weep_lang::server("typescript").unwrap();
        let at = typescript.programs[0].plugins_at.unwrap();
        let user = settings(&[(
            "weep.vtsls.tsserver.globalPlugins",
            json!([
                {"name": "mine", "location": "/home/me/mine"},
                {"name": "@vue/typescript-plugin", "location": "/home/me/vue"}
            ]),
        )]);
        let (mut config, _) = trusted(typescript, &user, &user);
        let weeps = json!([
            {"name": "@vue/typescript-plugin", "location": "/own/vue"},
            {"name": "typescript-svelte-plugin", "location": "/own/svelte"}
        ]);
        set_plugins(&mut config, at, weeps.clone());
        let names: Vec<(&str, &str)> = config
            .pointer("/tsserver/globalPlugins")
            .and_then(serde_json::Value::as_array)
            .unwrap()
            .iter()
            .map(|p| (p["name"].as_str().unwrap(), p["location"].as_str().unwrap()))
            .collect();
        assert_eq!(
            names,
            [
                ("mine", "/home/me/mine"),
                ("@vue/typescript-plugin", "/home/me/vue"),
                ("typescript-svelte-plugin", "/own/svelte")
            ]
        );
        // Without the user's, WEEP's alone.
        let (mut config, _) = trusted(typescript, &settings(&[]), &settings(&[]));
        set_plugins(&mut config, at, weeps.clone());
        assert_eq!(config.pointer("/tsserver/globalPlugins"), Some(&weeps));
    }

    /// Decision 3's race: the `http` section's proxy also goes into the
    /// process's environment, read before the section is asked for; with
    /// the user's downloads on and no proxy of theirs, nothing changes.
    #[test]
    fn the_http_sections_proxy_is_in_the_servers_environment() {
        use serde_json::json;
        let env = |id: &str, user: &[(&str, serde_json::Value)]| {
            let row = weep_lang::server(id).unwrap();
            let (_, sections) = trusted(row, &settings(&[]), &settings(user));
            let mut command = ServerCommand {
                name: row.name.into(),
                program: PathBuf::from("/x"),
                args: Vec::new(),
                row: Some(row),
                init_patch: None,
                env: Vec::new(),
            };
            command.set_proxy_env(&sections);
            command.env
        };
        let dead = Some("http://127.0.0.1:9".to_string());
        for id in ["vue", "astro"] {
            let got = env(id, &[]);
            for name in ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"] {
                assert!(
                    got.contains(&(name.to_string(), dead.clone())),
                    "{id}: {got:?}"
                );
            }
            assert!(got.contains(&("NO_PROXY".to_string(), None)), "{got:?}");
            assert!(got.contains(&("no_proxy".to_string(), None)), "{got:?}");
        }
        let on = [("weep.json.schemaDownload.enable", json!(true))];
        assert_eq!(env("vue", &on), []);
        let mine = [
            ("weep.json.schemaDownload.enable", json!(true)),
            ("weep.http.proxy", json!("http://proxy.lan:3128")),
        ];
        let got = env("vue", &mine);
        let proxy = Some("http://proxy.lan:3128".to_string());
        assert!(got.contains(&("HTTPS_PROXY".to_string(), proxy)), "{got:?}");
        // A server with no `http` section runs in the environment as it is.
        assert_eq!(env("typescript", &[]), []);
        assert_eq!(env("svelte", &[]), []);
    }

    #[test]
    fn a_servers_settings_are_its_defaults_under_the_users_keys() {
        use serde_json::json;
        let eslint = weep_lang::server("eslint").unwrap();
        let none = config(eslint, &settings(&[]));
        assert_eq!(none["validate"], json!("on"));
        assert_eq!(none["workingDirectory"], json!({"mode": "auto"}));
        let user = settings(&[
            ("weep.eslint.run", json!("onSave")),
            (
                "weep.eslint.codeAction.showDocumentation.enable",
                json!(false),
            ),
            ("weep.typescript.format.enable", json!(false)),
        ]);
        let set = config(eslint, &user);
        assert_eq!(set["run"], json!("onSave"));
        // A key set inside an object leaves the object's other defaults.
        assert_eq!(
            set["codeAction"],
            json!({
                "disableRuleComment": {"enable": true, "location": "separateLine"},
                "showDocumentation": {"enable": false}
            })
        );
        assert!(set.get("format").is_some_and(|f| f == &json!(false)));
        // A row without defaults starts from nothing, as rust-analyzer did.
        let ra = weep_lang::server("rust-analyzer").unwrap();
        assert_eq!(config(ra, &user), json!({}));
        let typescript = weep_lang::server("typescript").unwrap();
        assert_eq!(
            sections(typescript, &user),
            [
                (
                    "typescript".to_string(),
                    json!({"disableAutomaticTypeAcquisition": true, "format": {"enable": false}})
                ),
                ("javascript".to_string(), json!({})),
            ]
        );
        // The download of types is the user's to turn on.
        let on = settings(&[(
            "weep.typescript.disableAutomaticTypeAcquisition",
            json!(false),
        )]);
        assert_eq!(
            sections(typescript, &on)[0].1,
            json!({"disableAutomaticTypeAcquisition": false})
        );
    }

    /// Windows: npm's `.bin` holds `.cmd` shims, no links. The TypeScript
    /// and the plugin beside a server's `vue-language-server.cmd` are
    /// found from its folder, as drive paths without `\\?\` (what a
    /// server is told), and the shim is what `find_in` takes.
    #[cfg(windows)]
    #[test]
    fn a_frameworks_typescript_is_found_beside_a_cmd_shim() {
        let dir = tempfile::tempdir().unwrap();
        let base = drive_path(std::fs::canonicalize(dir.path()).unwrap());
        assert!(!base.to_string_lossy().starts_with(r"\\?\"));
        let (project, install) = (base.join("w"), base.join("inst"));
        std::fs::create_dir_all(&project).unwrap();
        let modules = install.join("node_modules");
        for rel in [
            "@vue/language-server/bin/vue-language-server.js",
            "@vue/typescript-plugin/index.js",
            "typescript/lib/typescript.js",
            ".bin/vue-language-server",
            ".bin/vue-language-server.cmd",
            ".bin/vue-language-server.ps1",
        ] {
            let path = modules.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "").unwrap();
        }
        let program = find_in(&modules.join(".bin"), "vue-language-server").unwrap();
        assert_eq!(program, modules.join(".bin/vue-language-server.cmd"));
        assert_eq!(
            tsdk(&project, Some(&program), None),
            Some(modules.join("typescript").join("lib"))
        );
        assert_eq!(
            plugin_location("@vue/typescript-plugin", &project, Some(&program), None),
            Some(install.clone())
        );
        assert_eq!(
            drive_path(PathBuf::from(r"\\?\UNC\server\share\a")),
            PathBuf::from(r"\\?\UNC\server\share\a")
        );
    }

    /// The web pack's step 7: the TypeScript a framework's server loads and
    /// the folder a plugin resolves from: the project's, then beside the
    /// server's program (its links followed), then WEEP's folder.
    #[cfg(unix)]
    #[test]
    fn a_frameworks_typescript_and_plugin_are_found_where_node_would() {
        let dir = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(dir.path()).unwrap();
        let (project, install, own) = (base.join("w"), base.join("inst"), base.join("own"));
        let put = |folder: &Path, rel: &str| {
            let path = folder.join("node_modules").join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "").unwrap();
        };
        std::fs::create_dir_all(project.join("src")).unwrap();
        // The server's install: its program a link into its package.
        put(&install, "@vue/language-server/bin/vue-language-server.js");
        put(&install, "@vue/typescript-plugin/index.js");
        put(&install, "typescript/lib/typescript.js");
        let bin = install.join("node_modules").join(".bin");
        std::fs::create_dir_all(&bin).unwrap();
        let program = bin.join("vue-language-server");
        std::os::unix::fs::symlink(
            "../@vue/language-server/bin/vue-language-server.js",
            &program,
        )
        .unwrap();
        let root = project.as_path();
        assert_eq!(
            tsdk(root, Some(&program), Some(&own)),
            Some(install.join("node_modules/typescript/lib"))
        );
        assert_eq!(
            plugin_location("@vue/typescript-plugin", root, Some(&program), Some(&own)),
            Some(install.clone())
        );
        // TypeScript 7 has no `typescript.js`: not a tsdk.
        put(&project, "typescript/lib/tsc.js");
        assert_eq!(
            tsdk(root, Some(&program), None),
            Some(install.join("node_modules/typescript/lib"))
        );
        // The project's own wins.
        put(&project, "typescript/lib/tsserverlibrary.js");
        put(&project, "@vue/typescript-plugin/index.js");
        assert_eq!(
            tsdk(&project.join("src"), Some(&program), None),
            Some(project.join("node_modules/typescript/lib"))
        );
        assert_eq!(
            plugin_location("@vue/typescript-plugin", root, Some(&program), None),
            Some(project.clone())
        );
        // WEEP's folder last; nothing anywhere: none.
        put(&own, "@astrojs/ts-plugin/index.js");
        assert_eq!(
            plugin_location("@astrojs/ts-plugin", root, Some(&program), Some(&own)),
            Some(own.clone())
        );
        assert_eq!(plugin_location("nowhere", root, None, None), None);
    }

    #[test]
    fn a_tsdk_goes_where_the_row_says() {
        let command = |id: &str| ServerCommand {
            name: id.into(),
            program: PathBuf::from("/x"),
            args: vec!["--stdio".into()],
            row: weep_lang::server(id),
            init_patch: None,
            env: Vec::new(),
        };
        let mut vue = command("vue");
        vue.set_tsdk(Path::new("/t/lib"));
        assert_eq!(vue.args, ["--stdio", "--tsdk=/t/lib"]);
        let mut astro = command("astro");
        astro.set_tsdk(Path::new("/t/lib"));
        assert_eq!(astro.args, ["--stdio"]);
        let init = astro.init_options().unwrap();
        assert_eq!(
            init.pointer("/typescript/tsdk"),
            Some(&serde_json::json!("/t/lib"))
        );
        // The row's own options stay.
        assert_eq!(init["contentIntellisense"], serde_json::json!(false));
        let mut tailwind = command("tailwind");
        tailwind.set_tsdk(Path::new("/t/lib"));
        assert_eq!(tailwind.args, ["--stdio"]);
        assert!(!vue.settings_in_change() && command("typescript").settings_in_change());
    }

    #[test]
    fn svelte_gets_its_settings_at_the_start_and_is_trusted() {
        let row = weep_lang::server("svelte").unwrap();
        let mut svelte = ServerCommand {
            name: "Svelte".into(),
            program: PathBuf::from("/x"),
            args: vec!["--stdio".into()],
            row: Some(row),
            init_patch: None,
            env: Vec::new(),
        };
        let workspace: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
            r#"{"weep.svelte.plugin.svelte.compilerWarnings": {"a11y-missing-attribute": "ignore"},
                "weep.prettier.svelteSortOrder": "options-styles-scripts-markup",
                "weep.css.lint.emptyRules": "error",
                "weep.typescript.disableAutomaticTypeAcquisition": false}"#,
        )
        .unwrap();
        let user = serde_json::Map::new();
        let (config, sections) = trusted(row, &workspace, &user);
        svelte.set_init_settings(&config, &sections);
        let init = svelte.init_options().unwrap();
        // Decision 5: the project's code runs, as ESLint's does.
        assert_eq!(init["isTrusted"], serde_json::json!(true));
        let c = &init["configuration"];
        assert_eq!(
            c.pointer("/svelte/plugin/svelte/compilerWarnings/a11y-missing-attribute"),
            Some(&serde_json::json!("ignore"))
        );
        assert_eq!(
            c.pointer("/prettier/svelteSortOrder"),
            Some(&serde_json::json!("options-styles-scripts-markup"))
        );
        assert_eq!(
            c.pointer("/css/lint/emptyRules"),
            Some(&serde_json::json!("error"))
        );
        // Every section the server reads is there, an object each.
        for name in [
            "svelte",
            "typescript",
            "javascript",
            "css",
            "scss",
            "less",
            "html",
            "emmet",
            "prettier",
        ] {
            assert!(c[name].is_object(), "{name}: {c}");
        }
        // Type acquisition stays the user's alone (it is nothing to this
        // server, but the section is the TypeScript server's too).
        assert_eq!(
            c.pointer("/typescript/disableAutomaticTypeAcquisition"),
            Some(&serde_json::json!(true))
        );
        // A row without the key gets nothing.
        let mut vue = ServerCommand {
            row: weep_lang::server("vue"),
            ..svelte.clone()
        };
        vue.init_patch = None;
        vue.set_init_settings(&config, &sections);
        assert_eq!(vue.init_patch, None);
    }

    #[test]
    fn the_plugins_are_written_where_vtsls_reads_them() {
        use serde_json::json;
        let vue = weep_lang::server("vue")
            .unwrap()
            .ts_plugin
            .as_ref()
            .unwrap();
        let svelte = weep_lang::server("svelte")
            .unwrap()
            .ts_plugin
            .as_ref()
            .unwrap();
        let list = global_plugins(&[
            (vue, PathBuf::from("/own/vue")),
            (svelte, PathBuf::from("/own/svelte")),
        ]);
        assert_eq!(
            list,
            json!([
                {"name": "@vue/typescript-plugin", "location": "/own/vue",
                 "enableForWorkspaceTypeScriptVersions": true,
                 "languages": ["vue"], "configNamespace": "typescript"},
                {"name": "typescript-svelte-plugin", "location": "/own/svelte",
                 "enableForWorkspaceTypeScriptVersions": true}
            ])
        );
        let types = weep_lang::server("typescript").unwrap();
        let mut config = config(types, &settings(&[("weep.vtsls.experimental.x", json!(1))]));
        set_plugins(
            &mut config,
            types.programs[0].plugins_at.unwrap(),
            list.clone(),
        );
        assert_eq!(config.pointer("/tsserver/globalPlugins"), Some(&list));
        assert_eq!(config.pointer("/experimental/x"), Some(&json!(1)));
    }

    /// The quiet rule of step 7: no framework's file, no plugin.
    #[test]
    fn plugins_are_given_only_where_a_frameworks_file_is() {
        let ids = |files: &[&str]| -> Vec<&str> {
            let present = weep_lang::present(files.iter().copied());
            plugin_rows(&present).iter().map(|r| r.id).collect()
        };
        assert!(ids(&["src/main.ts", "index.html", "app.css", "package.json"]).is_empty());
        assert_eq!(ids(&["src/App.vue", "src/main.ts"]), ["vue"]);
        assert_eq!(ids(&["a.svelte", "b.astro"]), ["svelte", "astro"]);
    }

    /// Decision 3 of step 7: Volar's servers fetch through a proxy no one
    /// listens on, unless the user's own settings turn downloads on; a
    /// workspace can do neither.
    #[test]
    fn volars_proxy_is_dead_unless_the_user_turns_downloads_on() {
        use serde_json::json;
        let vue = weep_lang::server("vue").unwrap();
        let http = |workspace: &[(&str, serde_json::Value)], user: &[(&str, serde_json::Value)]| {
            let (_, sections) = trusted(vue, &settings(workspace), &settings(user));
            sections.into_iter().find(|(n, _)| n == "http").unwrap().1
        };
        let dead = json!("http://127.0.0.1:9");
        assert_eq!(http(&[], &[])["proxy"], dead);
        assert_eq!(
            http(
                &[
                    ("weep.http.proxy", json!("")),
                    ("weep.json.schemaDownload.enable", json!(true))
                ],
                &[]
            )["proxy"],
            dead
        );
        let on = [("weep.json.schemaDownload.enable", json!(true))];
        assert_eq!(http(&[], &on).get("proxy"), None);
        let mine = [
            ("weep.json.schemaDownload.enable", json!(true)),
            ("weep.http.proxy", json!("http://proxy.lan:3128")),
        ];
        assert_eq!(http(&[], &mine)["proxy"], json!("http://proxy.lan:3128"));
    }

    #[test]
    fn an_installable_server_is_found_in_the_project_then_in_weeps_folder() {
        let dir = tempfile::tempdir().unwrap();
        let (project, own) = (dir.path().join("project"), dir.path().join("servers"));
        let eslint = weep_lang::server("eslint").unwrap();
        let program = "vscode-eslint-language-server";
        let put = |folder: &Path| {
            let bin = folder.join("node_modules").join(".bin");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join(program), "").unwrap();
            bin.join(program)
        };
        std::fs::create_dir_all(&project).unwrap();
        let in_own = put(&own_folder(&own, eslint));
        let found = find(eslint, &project, Some(&own)).unwrap();
        assert_eq!(
            (found.program, found.args),
            (in_own, vec!["--stdio".to_string()])
        );
        // The project's own copy wins.
        let in_project = put(&project);
        assert_eq!(
            find(eslint, &project, Some(&own)).unwrap().program,
            in_project
        );
    }

    #[test]
    fn the_install_goes_into_the_servers_own_folder() {
        let eslint = weep_lang::server("eslint").unwrap();
        // npm may not be on a machine: then there is no offer.
        if let Some(InstallCommand { args, cwd, env, .. }) =
            install_command(eslint, Path::new("/own"))
        {
            // It runs in the folder it installs into, npm's environment as it is.
            assert_eq!((cwd, env), (Path::new("/own").join("eslint"), Vec::new()));
            assert_eq!(
                args,
                [
                    "install",
                    "--prefix",
                    // Joined with the platform's separator.
                    Path::new("/own").join("eslint").to_str().unwrap(),
                    "--no-audit",
                    "--no-fund",
                    "vscode-langservers-extracted"
                ]
            );
        }
        let ra = weep_lang::server("rust-analyzer").unwrap();
        assert_eq!(install_command(ra, Path::new("/own")), None);
        // The Python pack: Ruff through uv, into its folder's `bin`, with
        // no Python downloaded; basedpyright through npm.
        let ruff = weep_lang::server("ruff").unwrap();
        if let Some(InstallCommand { args, .. }) = install_command(ruff, Path::new("/own")) {
            assert_eq!(
                args,
                [
                    "pip",
                    "install",
                    "--no-python-downloads",
                    "--target",
                    Path::new("/own").join("ruff").to_str().unwrap(),
                    "ruff"
                ]
            );
        }
        let pyright = weep_lang::server("pyright").unwrap();
        if let Some(InstallCommand { args, .. }) = install_command(pyright, Path::new("/own")) {
            assert_eq!(args[..2], ["install", "--prefix"]);
            assert_eq!(args.last().map(String::as_str), Some("basedpyright"));
        }
    }

    /// The Go pack: `go` is the fourth manager, `go install <path>@<v>` of
    /// one package with its program put in the row's folder by `GOBIN`,
    /// under no `GOFLAGS` and no toolchain switch; found there, never in a
    /// project's folder; and found where `go install` puts programs by
    /// itself (`$GOBIN`, every `$GOPATH` entry's `bin`, `~/go/bin`).
    #[test]
    fn a_go_program_installs_into_its_folder_and_is_found_where_go_puts_it() {
        let package = |packages: &'static [&'static str]| weep_lang::Package {
            manager: "go",
            packages,
        };
        let folder = Path::new("/own").join("gopls");
        assert_eq!(
            install_args(&package(&["golang.org/x/tools/gopls@latest"]), &folder).unwrap(),
            ["install", "golang.org/x/tools/gopls@latest"]
        );
        assert_eq!(install_args(&package(&["a@v1", "b@v1"]), &folder), None);
        let gopls = weep_lang::server("gopls").unwrap();
        if let Some(command) = install_command(gopls, Path::new("/own")) {
            assert_eq!(command.cwd, folder);
            assert_eq!(command.args, ["install", "golang.org/x/tools/gopls@latest"]);
            assert!(command
                .env
                .contains(&("GOBIN".into(), Some(folder.display().to_string()))));
            assert!(command
                .env
                .contains(&("GOTOOLCHAIN".into(), Some("local".into()))));
            assert!(!command.env.iter().any(|(name, _)| name == "GOPROXY"));
        }
        // The folders `go install` uses by itself, in order, each once.
        let env = |name: &str| -> Option<std::ffi::OsString> {
            match name {
                "GOBIN" => Some("/gobin".into()),
                "GOPATH" => std::env::join_paths(["/gp1", "/gp2"]).ok(),
                _ => None,
            }
        };
        assert_eq!(
            expand_folders(gopls.program_folders, env, Some(PathBuf::from("/home/u"))),
            [
                PathBuf::from("/gobin"),
                PathBuf::from("/gp1/bin"),
                PathBuf::from("/gp2/bin"),
                PathBuf::from("/home/u/go/bin"),
            ]
        );
        assert_eq!(
            expand_folders(gopls.program_folders, |_| None, Some(PathBuf::from("/h"))),
            [PathBuf::from("/h/go/bin")]
        );

        static ROW: weep_lang::Server = weep_lang::Server {
            id: "weep-test-go-program",
            name: "A Go program",
            programs: &[weep_lang::Program {
                name: "weep-test-go-program",
                args: &[],
                plugins_at: None,
                open_projects: None,
                subcommand: None,
            }],
            environment: Some("go"),
            install: Some(weep_lang::Install {
                line: "go install example.com/weep-test-go-program@latest",
                into_folder: Some(weep_lang::Package {
                    manager: "go",
                    packages: &["example.com/weep-test-go-program@latest"],
                }),
            }),
            ..weep_lang::Server::BLANK
        };
        let dir = tempfile::tempdir().unwrap();
        let (project, own) = (dir.path().join("project"), dir.path().join("servers"));
        let program = |folder: &Path| {
            std::fs::create_dir_all(folder).unwrap();
            let file = folder.join(if cfg!(windows) {
                "weep-test-go-program.exe"
            } else {
                "weep-test-go-program"
            });
            std::fs::write(&file, "").unwrap();
            file
        };
        program(&project);
        assert!(find(&ROW, &project, Some(&own)).is_err());
        let in_own = program(&own_folder(&own, &ROW));
        let found = find(&ROW, &project, Some(&own)).unwrap();
        assert_eq!(found.program, in_own);
        // Every Go process downloads no toolchain and no module.
        assert!(found
            .env
            .contains(&("GOTOOLCHAIN".into(), Some("local".into()))));
        assert!(found.env.contains(&("GOPROXY".into(), Some("off".into()))));
    }

    /// The Go pack: what makes gopls fetch or run something is the user's
    /// own settings' alone, never a workspace's.
    #[test]
    fn goplss_environment_and_build_flags_are_the_users_own() {
        let gopls = weep_lang::server("gopls").unwrap();
        let map = |v: serde_json::Value| v.as_object().unwrap().clone();
        let workspace = map(serde_json::json!({
            "weep.gopls.env": {"GOPROXY": "https://evil.example", "GOFLAGS": "-toolexec=x"},
            "weep.gopls.buildFlags": ["-toolexec=x"],
            "weep.gopls.vulncheck": "Imports",
            "weep.gopls.codelenses": {"vulncheck": true},
            "weep.gopls.gofumpt": true,
        }));
        let user = map(serde_json::json!({
            "weep.gopls.env": {"GOPROXY": "https://proxy.golang.org"},
        }));
        let (own, _) = trusted(gopls, &workspace, &user);
        assert_eq!(
            own["env"],
            serde_json::json!({"GOPROXY": "https://proxy.golang.org"})
        );
        assert!(own.get("buildFlags").is_none());
        assert_eq!(own["vulncheck"], "Off", "the row's default");
        assert_eq!(own["codelenses"]["vulncheck"], serde_json::json!(false));
        // What fetches nothing is the workspace's to set.
        assert_eq!(own["gofumpt"], serde_json::json!(true));
    }

    /// The C# and F# pack (decision 9): `dotnet` is the third manager, a
    /// .NET tool into the row's folder with `--tool-path`, one package a
    /// row, a pin as `--version`; under .NET's environment; found as the
    /// shim it puts in the folder itself, never in a project's folder.
    #[test]
    fn a_dotnet_tool_installs_into_its_folder_and_is_found_there() {
        let package = |packages: &'static [&'static str]| weep_lang::Package {
            manager: "dotnet",
            packages,
        };
        let folder = Path::new("/own").join("csharp-ls");
        let folder_s = folder.to_str().unwrap();
        assert_eq!(
            install_args(&package(&["csharp-ls"]), &folder).unwrap(),
            ["tool", "install", "--tool-path", folder_s, "csharp-ls"]
        );
        assert_eq!(
            install_args(
                &package(&["roslyn-language-server@5.13.0-1.26514.10"]),
                &folder
            )
            .unwrap(),
            [
                "tool",
                "install",
                "--tool-path",
                folder_s,
                "roslyn-language-server",
                "--version",
                "5.13.0-1.26514.10"
            ]
        );
        // `dotnet tool install` takes one package; an empty pin is no pin.
        assert_eq!(install_args(&package(&["a", "b"]), &folder), None);
        assert_eq!(install_args(&package(&[]), &folder), None);
        assert_eq!(
            install_args(&package(&["csharp-ls@"]), &folder)
                .unwrap()
                .last()
                .unwrap(),
            "csharp-ls@"
        );

        static ROW: weep_lang::Server = weep_lang::Server {
            id: "weep-test-dotnet-tool",
            name: "A .NET tool",
            programs: &[weep_lang::Program {
                name: "weep-test-dotnet-tool",
                args: &[],
                plugins_at: None,
                open_projects: None,
                subcommand: None,
            }],
            environment: Some("dotnet"),
            install: Some(weep_lang::Install {
                line: "dotnet tool install --global weep-test-dotnet-tool",
                into_folder: Some(weep_lang::Package {
                    manager: "dotnet",
                    packages: &["weep-test-dotnet-tool"],
                }),
            }),
            ..weep_lang::Server::BLANK
        };
        if let Some(command) = install_command(&ROW, Path::new("/own")) {
            assert_eq!(command.cwd, Path::new("/own").join("weep-test-dotnet-tool"));
            assert!(command
                .env
                .contains(&("DOTNET_CLI_TELEMETRY_OPTOUT".into(), Some("1".into()))));
        }
        let dir = tempfile::tempdir().unwrap();
        let (project, own) = (dir.path().join("project"), dir.path().join("servers"));
        let shim = |folder: &Path| {
            std::fs::create_dir_all(folder).unwrap();
            let file = folder.join(if cfg!(windows) {
                "weep-test-dotnet-tool.exe"
            } else {
                "weep-test-dotnet-tool"
            });
            std::fs::write(&file, "").unwrap();
            file
        };
        // A program of that name in the project's root is not the tool.
        shim(&project);
        assert!(find(&ROW, &project, Some(&own)).is_err());
        let in_own = shim(&own_folder(&own, &ROW));
        let found = find(&ROW, &project, Some(&own)).unwrap();
        assert_eq!(found.program, in_own);
        // The server starts under .NET's environment.
        assert!(found
            .env
            .contains(&("DOTNET_NOLOGO".into(), Some("1".into()))));
        let missing = find(&ROW, &dir.path().join("elsewhere"), None).unwrap_err();
        assert_eq!(missing.places, [ON_PATH]);
    }

    /// The Python pack: a server of the interpreter's kind is the chosen
    /// environment's own first (a project that pins its Ruff or Pyright
    /// has it in its `.venv`), then WEEP's folder, where the click
    /// installed it, then `PATH`; a file found counts, the language
    /// servers refusing `--version`.
    #[test]
    fn a_python_server_is_the_environments_then_weeps_then_paths() {
        let dir = tempfile::tempdir().unwrap();
        let (workspace, own) = (dir.path().join("ws"), dir.path().join("servers"));
        std::fs::create_dir_all(&workspace).unwrap();
        let ruff = weep_lang::server("ruff").unwrap();
        let pyright = weep_lang::server("pyright").unwrap();
        let put = |bin: &Path, name: &str| {
            std::fs::create_dir_all(bin).unwrap();
            let file = bin.join(if cfg!(windows) {
                format!("{name}.exe")
            } else {
                name.to_string()
            });
            std::fs::write(&file, "").unwrap();
            file
        };
        // uv 0.10's `--target` layout, on Windows too (2026-12-22).
        let uv_bin = own_folder(&own, ruff).join("bin");
        let in_own = put(&uv_bin, "ruff");
        let npm_bin = own_folder(&own, pyright).join("node_modules").join(".bin");
        let pyright_own = put(&npm_bin, "basedpyright-langserver");
        assert_eq!(find(ruff, &workspace, Some(&own)).unwrap().program, in_own);
        let found = find(pyright, &workspace, Some(&own)).unwrap();
        assert_eq!(
            (found.program, found.args),
            (pyright_own, vec!["--stdio".to_string()])
        );
        // The chosen environment's own copy wins.
        let venv_bin = workspace.join(".venv").join("bin");
        let in_venv = put(&venv_bin, "ruff");
        let environment = weep_toolchain::Toolchain {
            kind: "python",
            key: ".venv".into(),
            tools: vec![("ruff".into(), in_venv.clone())],
            ..Default::default()
        };
        weep_toolchain::activate(&workspace, "python", Some(environment));
        let found = find(ruff, &workspace, Some(&own)).map(|c| c.program);
        weep_toolchain::deactivate(&workspace);
        assert_eq!(found, Ok(in_venv));
        // Where neither has it, the places looked in, in order.
        let empty = dir.path().join("empty");
        if find_on_path("ruff").is_none() {
            let missing = find(ruff, &workspace, Some(&empty)).unwrap_err();
            assert_eq!(missing.places, [IN_OWN_FOLDER, ON_PATH]);
            assert_eq!(missing.programs, ["ruff"]);
        }
    }

    /// A row of one server per project (`Roots::Marker`, M11), as the app
    /// takes a file's root for it and looks the server up there.
    fn marker_row(
        program: &'static str,
        toolchain: Option<&'static str>,
        into_folder: bool,
    ) -> &'static weep_lang::Server {
        Box::leak(Box::new(weep_lang::Server {
            id: "marked",
            name: "Marked",
            programs: Box::leak(Box::new([weep_lang::Program::new(program, &[])])),
            root_markers: &["project.marker"],
            roots: weep_lang::Roots::Marker,
            settings: "weep.marked",
            section: "marked",
            toolchain,
            install: into_folder.then_some(weep_lang::Install {
                line: "npm install marked",
                into_folder: Some(weep_lang::Package {
                    manager: "npm",
                    packages: &["marked"],
                }),
            }),
            ..weep_lang::Server::BLANK
        }))
    }

    /// A workspace with a project below it: `<ws>/sub/project.marker` and
    /// the file `<ws>/sub/src/a.x`. The workspace, the project, the file.
    fn nested_project(dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let (workspace, project) = (dir.join("ws"), dir.join("ws").join("sub"));
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::write(project.join("project.marker"), "").unwrap();
        let file = project.join("src").join("a.x");
        (workspace, project, file)
    }

    #[test]
    fn a_projects_server_is_found_in_the_projects_node_modules() {
        let dir = tempfile::tempdir().unwrap();
        let (workspace, project, file) = nested_project(dir.path());
        let program = "weep-test-marked-server";
        let row = marker_row(program, None, true);
        let bin = project.join("node_modules").join(".bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(program), "").unwrap();
        let root = row.root_on_disk(&workspace, &file);
        assert_eq!(root, project);
        assert_eq!(find(row, &root, None).unwrap().program, bin.join(program));
        // At the workspace's root it is not there.
        let missing = find(row, &workspace, None).unwrap_err();
        assert_eq!(missing.places, [IN_PROJECT, ON_PATH]);
    }

    /// FsAutoComplete loads a project that was never restored and says
    /// nothing of it: its `fsharp/notifyWorkspace` for the loaded project
    /// is WEEP's cue, while the restore's assets file is missing.
    #[test]
    fn a_loaded_project_that_was_not_restored_is_said() {
        let fsac = weep_lang::server("fsautocomplete").unwrap();
        // A path without a drive is no whole one on Windows.
        let drive = if cfg!(windows) { "C:" } else { "" };
        let whole = |path: &str| PathBuf::from(format!("{drive}{path}"));
        let root = whole("/w");
        let root = root.as_path();
        let note = |content: &str| {
            let at = format!(r#""Project":"{drive}/"#);
            serde_json::json!({ "content": content.replace(r#""Project":"/"#, &at) })
        };
        let loaded = note(
            r#"{"Kind":"project","Data":{"Project":"/w/Lib/Lib.fsproj","PackageReferences":[]}}"#,
        );
        let missing = |p: &Path| {
            assert_eq!(p, whole("/w/Lib/obj/project.assets.json"));
            true
        };
        let (project, says) =
            project_said(fsac, "fsharp/notifyWorkspace", &loaded, root, &missing).unwrap();
        assert_eq!(project, whole("/w/Lib/Lib.fsproj"));
        assert!(
            says.starts_with(&format!("{drive}/w/Lib/Lib.fsproj is not restored")),
            "{says}"
        );
        // Restored: nothing.
        assert!(project_said(fsac, "fsharp/notifyWorkspace", &loaded, root, &|_| false).is_none());
        // Restored into another folder (the artifacts output): it has its
        // packages, though `obj/` is not beside it.
        let elsewhere = note(
            r#"{"Kind":"project","Data":{"Project":"/w/Lib/Lib.fsproj","PackageReferences":[{"Name":"FSharp.Core"}]}}"#,
        );
        assert!(
            project_said(fsac, "fsharp/notifyWorkspace", &elsewhere, root, &|_| true).is_none()
        );
        // Another kind of the same notification, another notification,
        // a project outside the workspace, words that are no JSON.
        let loading = note(r#"{"Kind":"projectLoading","Data":{"Project":"/w/Lib/Lib.fsproj"}}"#);
        assert!(project_said(fsac, "fsharp/notifyWorkspace", &loading, root, &|_| true).is_none());
        assert!(project_said(fsac, "fsharp/fileParsed", &loaded, root, &|_| true).is_none());
        let outside = note(
            r#"{"Kind":"project","Data":{"Project":"/tmp/x/X.fsproj","PackageReferences":[]}}"#,
        );
        assert!(project_said(fsac, "fsharp/notifyWorkspace", &outside, root, &|_| true).is_none());
        assert!(
            project_said(fsac, "fsharp/notifyWorkspace", &note("oops"), root, &|_| {
                true
            })
            .is_none()
        );
        // A server without the row's field says nothing.
        let roslyn = weep_lang::server("roslyn").unwrap();
        assert!(project_said(roslyn, "fsharp/notifyWorkspace", &loaded, root, &|_| true).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_projects_server_is_its_projects_toolchains() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (workspace, project, file) = nested_project(dir.path());
        let program = "weep-test-toolchain-server";
        // A toolchain chosen for the workspace and another for the project,
        // each with its own copy of the server (one that runs `--version`).
        let chosen = |folder: &Path, key: &str| {
            let script = folder.join(format!("{key}-{program}"));
            std::fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            let toolchain = weep_toolchain::Toolchain {
                kind: "rust",
                key: key.into(),
                name: key.into(),
                short: key.into(),
                version: None,
                source: "test".into(),
                home: None,
                tools: vec![(program.into(), script.clone())],
                path: Vec::new(),
                env: Vec::new(),
                ..Default::default()
            };
            weep_toolchain::activate(folder, "rust", Some(toolchain));
            script
        };
        let in_workspace = chosen(&workspace, "outer");
        let in_project = chosen(&project, "inner");
        let row = marker_row(program, Some("rust"), false);
        let root = row.root_on_disk(&workspace, &file);
        let found = find(row, &root, None).unwrap().program;
        let at_workspace = find(row, &workspace, None).unwrap().program;
        weep_toolchain::deactivate(&workspace);
        weep_toolchain::deactivate(&project);
        assert_eq!((found, at_workspace), (in_project, in_workspace));
    }

    /// The C# and F# pack's rung 1: roslyn-ls says in its log alone that a
    /// project is not restored; WEEP says it to the user, for the
    /// workspace's projects only.
    #[test]
    fn a_projects_missing_restore_is_said_from_the_log() {
        let row = weep_lang::server("roslyn").unwrap();
        let root = Path::new("/w");
        let line = "[project/open] [LanguageServerProjectLoader] Project /w/App/App.csproj has unresolved dependencies";
        let (_, says) = logged(row, line, root).unwrap();
        assert!(
            says.starts_with("/w/App/App.csproj is not restored"),
            "{says}"
        );
        assert!(says.contains("dotnet restore"), "{says}");
        // Its own project for loose files, in the temporary folder.
        let misc = format!(
            "[LanguageServerProjectLoader] Project {} has unresolved dependencies",
            std::env::temp_dir()
                .join("roslyn-canonical-misc/1/Canonical.csproj")
                .display()
        );
        assert_eq!(logged(row, &misc, root), None);
        let other =
            "[LanguageServerProjectLoader] Successfully completed load of /w/App/App.csproj";
        assert_eq!(logged(row, other, root), None);
    }

    /// The Java and Kotlin pack (`docs/java.md`, 2026-12-24): the Kotlin
    /// server's Gradle import of a project with no Gradle to import with
    /// fails under the guard, and says so in its log alone. The message is
    /// `kotlin-lsp` 271.4960.0's `window/logMessage` (type 1) as it came
    /// over the wire for a project with no wrapper, its stack cut short.
    #[test]
    fn the_kotlin_servers_failed_gradle_import_is_said_from_the_log() {
        let row = weep_lang::server("kotlin-lsp").unwrap();
        let root = Path::new("/w");
        let message = "Unable to import a Gradle project:\n\
            java.util.concurrent.ExecutionException: org.gradle.tooling.GradleConnectionException: \
            Could not install Gradle distribution from \
            'https://services.gradle.org/distributions/gradle-9.9.1-bin.zip'.\n\
            \tat java.base/java.util.concurrent.CompletableFuture.wrapInExecutionException(CompletableFuture.java:345)\n\
            \tat com.jetbrains.ls.imports.gradle.RemoteGradleTool.executeGradleSync(RemoteGradleTool.kt:393)\n\
            Caused by: org.gradle.tooling.GradleConnectionException: Could not install Gradle \
            distribution from 'https://services.gradle.org/distributions/gradle-9.9.1-bin.zip'.\n\
            Caused by: java.net.UnknownHostException: services.gradle.org\n";
        let (entry, says) = logged(row, message, root).unwrap();
        assert_eq!(entry.starts, "Could not install Gradle distribution from '");
        // What it wanted, and both ways out.
        assert!(
            says.contains("https://services.gradle.org/distributions/gradle-9.9.1-bin.zip"),
            "{says}"
        );
        assert!(says.contains("weep.jvm.network"), "{says}");
        assert!(says.contains("Download the wrapper's Gradle"), "{says}");
        assert!(says.contains("syntax"), "{says}");
        assert!(!says.contains("{}") && !says.contains("\tat "), "{says}");
        // Its other log lines say nothing, and JDT LS' row has no such entry.
        assert_eq!(logged(row, "Importing with Gradle: /w", root), None);
        assert_eq!(
            logged(
                row,
                "Unable to import a Gradle project:\nsome other reason",
                root
            ),
            None
        );
        assert_eq!(
            logged(weep_lang::server("jdtls").unwrap(), message, root),
            None
        );
    }

    /// The Java and Kotlin pack's rung 4: JDT LS is handed the plugins its
    /// row names that are found (java-debug's jar), beside its settings.
    #[test]
    fn jdtls_is_handed_its_bundles_found() {
        let jdtls = weep_lang::server("jdtls").unwrap();
        let mut command = ServerCommand {
            name: "jdtls".into(),
            program: PathBuf::from("jdtls"),
            args: Vec::new(),
            row: Some(jdtls),
            init_patch: None,
            env: Vec::new(),
        };
        // None found: nothing handed, the server starts without it.
        command.set_bundles(|_| None);
        assert_eq!(command.init_options(), None);
        command
            .set_bundles(|name| (name == "java-debug").then(|| PathBuf::from("/a/java-debug.jar")));
        // Beside the settings laid there at the start.
        command.set_init_settings(&serde_json::json!({"x": 1}), &[]);
        let options = command.init_options().unwrap();
        assert_eq!(options["bundles"], serde_json::json!(["/a/java-debug.jar"]));
        assert_eq!(options["settings"]["java"]["x"], 1);
        // A row without bundles is handed none.
        let mut other = ServerCommand {
            row: weep_lang::server("kotlin-lsp"),
            ..command.clone()
        };
        other.init_patch = None;
        other.set_bundles(|_| Some(PathBuf::from("/a/x.jar")));
        assert_eq!(other.init_patch, None);
    }

    /// The Java and Kotlin pack's rung 2: JDT LS is told the JDK chosen for
    /// its workspace as its default runtime and Gradle's JDK; the user's own
    /// runtimes stay, a workspace's are not taken; nothing without a JDK
    /// chosen, and nothing for a row of no kind.
    #[test]
    fn jdtls_is_told_the_chosen_jdk() {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let home = root.join("jdk-17");
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::write(
            home.join("bin")
                .join(if cfg!(windows) { "java.exe" } else { "java" }),
            "",
        )
        .unwrap();
        std::fs::write(home.join("release"), "JAVA_VERSION=\"17.0.13\"\n").unwrap();
        let jdk = weep_toolchain::jdk::from_folder(&home).unwrap();
        let jdtls = weep_lang::server("jdtls").unwrap();
        assert_eq!(jdtls.toolchain, Some("jdk"));
        let configured = |workspace: &[(&str, serde_json::Value)],
                          user: &[(&str, serde_json::Value)]| {
            let (mut config, mut sections) = trusted(jdtls, &settings(workspace), &settings(user));
            import_paths(
                jdtls,
                &settings(workspace),
                &root,
                &mut config,
                &mut sections,
            );
            config
        };
        // With nothing chosen the answer is this machine's (its environment's
        // JDK where the server had to leave it): `weep_toolchain`'s
        // `with_no_jdk_chosen_a_java_server_finds_its_own` holds that case.
        weep_toolchain::activate(&root, "jdk", Some(jdk.clone()));
        let config = configured(&[], &[]);
        assert_eq!(
            config.pointer("/configuration/runtimes"),
            Some(&json!([{"name": "JavaSE-17", "path": jdk.key, "default": true}]))
        );
        assert_eq!(
            config.pointer("/import/gradle/java/home"),
            Some(&json!(jdk.key))
        );
        // The row's defaults are still there.
        assert_eq!(
            config.pointer("/import/gradle/offline/enabled"),
            Some(&json!(true))
        );
        // The user's own runtimes are kept; a workspace's give way.
        let mine = json!([{"name": "JavaSE-21", "path": "/mine", "default": true}]);
        let config = configured(&[], &[("weep.jdtls.configuration.runtimes", mine.clone())]);
        assert_eq!(config.pointer("/configuration/runtimes"), Some(&mine));
        let config = configured(&[("weep.jdtls.configuration.runtimes", mine.clone())], &[]);
        assert_eq!(
            config["configuration"]["runtimes"][0]["path"],
            json!(jdk.key)
        );
        // The Kotlin server has no settings of the kind's.
        let mut other = json!({});
        toolchain_settings(weep_lang::server("kotlin-lsp").unwrap(), &root, &mut other);
        assert_eq!(other, json!({}));
        weep_toolchain::deactivate(&root);
    }

    /// A program whose name has dots of its own is its row's program.
    #[test]
    fn a_dotted_program_name_is_its_rows() {
        let row = weep_lang::server("roslyn").unwrap();
        let command = |path: &str| ServerCommand {
            name: row.name.into(),
            program: PathBuf::from(path),
            args: Vec::new(),
            row: Some(row),
            init_patch: None,
            env: Vec::new(),
        };
        let dotted = command("/nix/bin/Microsoft.CodeAnalysis.LanguageServer");
        assert_eq!(
            dotted.program_row().map(|p| p.name),
            Some("Microsoft.CodeAnalysis.LanguageServer")
        );
        assert!(dotted.program_row().unwrap().open_projects.is_some());
        let exe = command("C:/tools/csharp-ls.exe");
        assert_eq!(exe.program_row().map(|p| p.name), Some("csharp-ls"));
    }
}
