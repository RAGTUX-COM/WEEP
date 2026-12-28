use super::*;
use crate::find_on;
use std::fs;

/// A scratch home with environments and version managers' folders in it.
struct Machine {
    dir: tempfile::TempDir,
}

/// An empty file, its folders made.
fn touch(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "").unwrap();
}

/// The folder of a venv's programs.
fn venv_bin(dir: &Path) -> PathBuf {
    dir.join(if cfg!(windows) { "Scripts" } else { "bin" })
}

/// Where an installation (and a conda prefix) keeps its interpreter.
fn install_python(dir: &Path) -> PathBuf {
    if cfg!(windows) {
        dir.join("python.exe")
    } else {
        dir.join("bin").join("python3")
    }
}

impl Machine {
    fn new() -> Machine {
        Machine {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn home(&self) -> PathBuf {
        // macOS' temp folder is a link; the tests compare real paths.
        fs::canonicalize(self.dir.path()).unwrap()
    }

    /// A virtual environment as `python -m venv` lays it out, with the
    /// given `pyvenv.cfg`.
    fn venv_with(&self, folder: &str, cfg: &str) -> PathBuf {
        let dir = self.home().join(folder);
        let bin = venv_bin(&dir);
        for tool in ["python", "python3", "pip"] {
            touch(&bin.join(exe(tool)));
        }
        fs::write(dir.join("pyvenv.cfg"), cfg).unwrap();
        dir
    }

    fn venv(&self, folder: &str, version: &str) -> PathBuf {
        self.venv_with(
            folder,
            &format!(
                "home = /usr/bin\ninclude-system-site-packages = false\nversion = {version}\n"
            ),
        )
    }

    /// An installation of its own (pyenv's, uv's): `bin/python3` and `pip`.
    fn install(&self, folder: &str) -> PathBuf {
        let dir = self.home().join(folder);
        touch(&install_python(&dir));
        touch(&install_python(&dir).with_file_name(exe("pip3")));
        dir
    }

    /// A conda prefix with Python `version` (and a package whose name
    /// starts like Python's).
    fn conda(&self, folder: &str, version: &str) -> PathBuf {
        let dir = self.home().join(folder);
        let meta = dir.join("conda-meta");
        touch(&meta.join(format!("python-{version}-h5148396_0.json")));
        touch(&meta.join("python-dateutil-2.9.0-pyhd8ed1ab_0.json"));
        touch(&if cfg!(windows) {
            dir.join("python.exe")
        } else {
            dir.join("bin").join("python")
        });
        dir
    }

    fn env(&self, path: Option<OsString>) -> Env {
        let home = self.home();
        Env {
            path,
            virtual_env: None,
            conda_prefix: None,
            uv_project_environment: None,
            uv_python: Some(home.join("uv/python")),
            pyenv: Some(home.join(".pyenv")),
            asdf: Some(home.join(".asdf")),
            mise: Some(home.join("mise")),
            conda_installs: vec![home.join("miniconda3"), home.join("anaconda3")],
            conda_environments: Some(home.join(".conda/environments.txt")),
            poetry_virtualenvs: None,
            poetry_config: None,
            poetry_cache: Some(home.join(".cache/pypoetry")),
            workon_home: Some(home.join(".local/share/virtualenvs")),
            pipenv_venv_name: None,
            tool_vars: Vec::new(),
            installs: Vec::new(),
            frameworks: Vec::new(),
            homebrew: Vec::new(),
        }
    }

    fn workspace(&self) -> PathBuf {
        let dir = self.home().join("work");
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}

fn keys(d: &Discovery) -> Vec<&str> {
    d.toolchains.iter().map(|t| t.key.as_str()).collect()
}

fn key(path: &Path) -> String {
    path.display().to_string()
}

fn path_of(dirs: &[PathBuf]) -> Option<OsString> {
    Some(std::env::join_paths(dirs).unwrap())
}

#[test]
fn the_workspaces_environments_are_found_and_the_root_one_wins() {
    let m = Machine::new();
    let root = m.workspace();
    let dot = m.venv("work/.venv", "3.12.4");
    touch(&venv_bin(&dot).join(exe("ruff")));
    touch(&venv_bin(&dot).join(exe("basedpyright-langserver")));
    // uv's and virtualenv's form of the version.
    let plain = m.venv_with(
        "work/venv",
        "home = /x\nimplementation = CPython\nuv = 0.11.21\nversion_info = 3.11.9.final.0\n",
    );
    // `.env` is usually a file of variables, and `env` a folder that is no
    // environment: neither is one.
    fs::write(root.join(".env"), "SECRET=1\n").unwrap();
    touch(&root.join("env/bin/python3"));
    let found = discover_in(&root, &m.env(None));
    assert_eq!(keys(&found), [key(&dot), key(&plain)]);
    assert_eq!(found.detected, Some(key(&dot)));
    assert_eq!(found.reason.as_deref(), Some(".venv"));
    let venv = found.find(&key(&dot)).unwrap();
    assert_eq!(venv.version.as_deref(), Some("3.12.4"));
    assert_eq!(venv.source, "workspace");
    assert_eq!(venv.home.as_deref(), Some(dot.as_path()));
    let bin = venv_bin(&dot);
    assert_eq!(venv.path, vec![bin.clone()]);
    assert_eq!(
        venv.env,
        vec![("VIRTUAL_ENV".to_string(), dot.display().to_string())]
    );
    // Every program of the environment, the project's own servers too, and
    // `python` and `python3` both the interpreter.
    let interpreter = install_python_of_venv(&dot);
    assert_eq!(venv.tool("python"), Some(interpreter.as_path()));
    assert_eq!(venv.tool("python3"), Some(interpreter.as_path()));
    assert_eq!(venv.tool("pip"), Some(bin.join(exe("pip")).as_path()));
    assert_eq!(venv.tool("ruff"), Some(bin.join(exe("ruff")).as_path()));
    assert!(venv.tool("basedpyright-langserver").is_some());
    let other = found.find(&key(&plain)).unwrap();
    assert_eq!(other.version.as_deref(), Some("3.11.9"));
}

/// The interpreter a fake venv's toolchain names.
fn install_python_of_venv(dir: &Path) -> PathBuf {
    let bin = venv_bin(dir);
    if cfg!(windows) {
        bin.join("python.exe")
    } else {
        bin.join("python3")
    }
}

#[test]
fn one_environment_below_the_root_is_detected_and_two_are_not() {
    let m = Machine::new();
    let root = m.workspace();
    let backend = m.venv("work/backend/.venv", "3.12.4");
    // Hidden folders, `node_modules` and an environment's own folders are
    // not looked into.
    m.venv("work/.cache/.venv", "3.12.4");
    m.venv("work/node_modules/venv", "3.12.4");
    let found = discover_in(&root, &m.env(None));
    assert_eq!(keys(&found), [key(&backend)]);
    assert_eq!(found.detected, Some(key(&backend)));
    let below = Path::new("backend").join(".venv").display().to_string();
    assert_eq!(found.reason, Some(below));
    // Two projects' environments: neither is the workspace's.
    let frontend = m.venv("work/tools/venv", "3.11.9");
    let found = discover_in(&root, &m.env(None));
    assert_eq!(keys(&found), [key(&backend), key(&frontend)]);
    assert_eq!(found.detected, None);
    // One at the root wins over both.
    let dot = m.venv("work/.venv", "3.13.1");
    let found = discover_in(&root, &m.env(None));
    assert_eq!(found.detected, Some(key(&dot)));
}

#[test]
fn uvs_project_environment_is_relative_to_the_root_and_wins() {
    let m = Machine::new();
    let root = m.workspace();
    m.venv("work/.venv", "3.12.4");
    let custom = m.venv("work/envs/project", "3.13.1");
    let env = Env {
        uv_project_environment: Some(PathBuf::from("envs/project")),
        ..m.env(None)
    };
    let found = discover_in(&root, &env);
    assert_eq!(found.detected, Some(key(&custom)));
    assert_eq!(found.reason.as_deref(), Some("UV_PROJECT_ENVIRONMENT"));
    assert_eq!(found.toolchains[0].source, "UV_PROJECT_ENVIRONMENT");
}

#[test]
fn every_managers_interpreters_are_found_from_their_folders() {
    let m = Machine::new();
    let home = m.home();
    // uv: a folder per interpreter, named with its implementation and
    // platform; its own `.lock` and `.cache` and its minor version links
    // are no interpreters.
    let uv = m.install("uv/python/cpython-3.12.7-linux-x86_64-gnu");
    m.install("uv/python/pypy-3.10.14-linux-x86_64-gnu");
    m.install("uv/python/.cache");
    // pyenv: versions by name, a pyenv-virtualenv environment as a link by
    // its name, the shims never.
    let pyenv = m.install(".pyenv/versions/3.11.9");
    m.install(".pyenv/versions/pypy3.10-7.3.17");
    touch(&home.join(".pyenv/shims").join(exe("python")));
    m.install("asdf-elsewhere/installs/python/3.9.0");
    m.install(".asdf/installs/python/3.10.14");
    m.install("mise/installs/python/3.13.1");
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&uv, home.join("uv/python/cpython-3.12-linux-x86_64-gnu")).unwrap();
        let env = m.venv(".pyenv/versions/3.11.9/envs/tools", "3.11.9");
        symlink(&env, home.join(".pyenv/versions/tools")).unwrap();
        symlink(
            home.join("mise/installs/python/3.13.1"),
            home.join("mise/installs/python/3.13"),
        )
        .unwrap();
    }
    // conda: each install's base and `envs`, and what environments.txt
    // lists (a prefix made by its path among them); a prefix gone, or one
    // without Python, is left out.
    let base = m.conda("miniconda3", "3.12.2");
    let data = m.conda("miniconda3/envs/data", "3.11.5");
    fs::create_dir_all(home.join("miniconda3/envs/empty/conda-meta")).unwrap();
    let by_path = m.conda("elsewhere/prefixenv", "3.10.4");
    let list = [
        key(&base),
        key(&data),
        key(&by_path),
        key(&home.join("gone")),
    ]
    .join("\n");
    fs::create_dir_all(home.join(".conda")).unwrap();
    fs::write(home.join(".conda/environments.txt"), list + "\n").unwrap();

    let root = m.workspace();
    let found = discover_in(&root, &m.env(None));
    let mut expected = vec![
        "uv:pypy-3.10.14-linux-x86_64-gnu",
        "uv:cpython-3.12.7-linux-x86_64-gnu",
        "pyenv:pypy3.10-7.3.17",
        "pyenv:3.11.9",
    ];
    if cfg!(unix) {
        expected.push("pyenv:tools");
    }
    expected.extend(["asdf:3.10.14", "mise:3.13.1", "conda:base", "conda:data"]);
    let by_path_key = key(&by_path);
    expected.push(&by_path_key);
    assert_eq!(keys(&found), expected);

    let uv_t = found.find("uv:cpython-3.12.7-linux-x86_64-gnu").unwrap();
    assert_eq!(uv_t.version.as_deref(), Some("3.12.7"));
    assert_eq!(uv_t.short, "uv 3.12.7");
    assert_eq!(uv_t.source, "uv");
    assert!(uv_t.env.is_empty(), "a base interpreter sets no variable");
    let python = install_python(&uv);
    assert_eq!(uv_t.tool("python"), Some(python.as_path()));
    assert_eq!(uv_t.path, vec![python.parent().unwrap().to_path_buf()]);
    let pypy = found.find("uv:pypy-3.10.14-linux-x86_64-gnu").unwrap();
    assert_eq!(pypy.short, "uv pypy 3.10.14");
    assert_eq!(
        found.find("pyenv:3.11.9").unwrap().home.as_deref(),
        Some(pyenv.as_path())
    );
    // pyenv's PyPy is named by its Python's version.
    let pyenv_pypy = found.find("pyenv:pypy3.10-7.3.17").unwrap();
    assert_eq!(pyenv_pypy.version.as_deref(), Some("3.10"));
    if cfg!(unix) {
        let tools = found.find("pyenv:tools").unwrap();
        assert!(tools.env.iter().any(|(k, _)| k == "VIRTUAL_ENV"));
    }
    let conda = found.find("conda:data").unwrap();
    assert_eq!(conda.version.as_deref(), Some("3.11.5"));
    assert_eq!(
        conda.env,
        vec![("CONDA_PREFIX".to_string(), data.display().to_string())]
    );
    assert_eq!(
        found.find("conda:base").unwrap().version.as_deref(),
        Some("3.12.2")
    );
    // Nothing on PATH and nothing pinned: the highest base interpreter (an
    // environment's packages are another project's).
    assert_eq!(found.detected.as_deref(), Some("mise:3.13.1"));
    assert_eq!(found.reason.as_deref(), Some("highest installed"));
    assert_eq!(found.missing, None);
}

/// The interpreters on PATH: one per real file, an environment's `bin`
/// as that environment, a version manager's shim never.
#[cfg(unix)]
#[test]
fn the_interpreters_on_path_are_one_per_real_file_without_shims() {
    use std::os::unix::fs::symlink;
    let m = Machine::new();
    let home = m.home();
    let sys = home.join("sys/bin");
    touch(&sys.join("python3.12"));
    touch(&sys.join("python3.11"));
    touch(&sys.join("pip3"));
    symlink(sys.join("python3.12"), sys.join("python3")).unwrap();
    let shims = home.join(".asdf/shims");
    touch(&shims.join("python3"));
    let activated = m.venv("activated", "3.13.0");
    let env = m.env(path_of(&[
        shims.clone(),
        sys.clone(),
        activated.join("bin"),
    ]));
    let root = m.workspace();
    let found = discover_in(&root, &env);
    let (py3, py311) = (sys.join("python3"), sys.join("python3.11"));
    assert_eq!(keys(&found), [key(&py3), key(&py311), key(&activated)]);
    let first = found.find(&key(&py3)).unwrap();
    assert_eq!(first.source, "PATH");
    assert_eq!(first.version, None, "known once it is asked");
    assert!(
        first.path.is_empty() && first.env.is_empty(),
        "no PATH of its own"
    );
    assert_eq!(first.home, None);
    assert_eq!(first.tool("python"), Some(py3.as_path()));
    assert_eq!(first.tool("pip3"), Some(sys.join("pip3").as_path()));
    assert_eq!(first.tool("pip"), None);
    let second = found.find(&key(&py311)).unwrap();
    assert_eq!(second.tool("python3.11"), Some(py311.as_path()));
    assert_eq!(second.tool("python3"), Some(py311.as_path()));
    let venv = found.find(&key(&activated)).unwrap();
    assert!(venv.env.iter().any(|(k, _)| k == "VIRTUAL_ENV"));
    // The shim was passed over: PATH's first real interpreter is detected.
    assert_eq!(found.detected, Some(key(&py3)));
    assert_eq!(found.reason.as_deref(), Some("PATH"));
    // One known to be Python 2 is passed over too.
    let mut found = found;
    for t in &mut found.toolchains {
        if t.key == key(&py3) {
            t.version = Some("2.7.18".into());
        }
    }
    let keys_on_path = path_keys(&found, &env);
    detect(&mut found, &root, &keys_on_path);
    assert_eq!(found.detected, Some(key(&py311)));
    // The environment WEEP runs in is found by its variable alone.
    let outside = m.venv("elsewhere/env", "3.12.1");
    let env = Env {
        virtual_env: Some(outside.clone()),
        ..m.env(None)
    };
    let found = discover_in(&root, &env);
    assert_eq!(keys(&found), [key(&outside)]);
    assert_eq!(found.toolchains[0].source, "VIRTUAL_ENV");
}

/// pyenv's shims first on PATH stand for pyenv's global version.
#[cfg(unix)]
#[test]
fn pyenvs_shims_stand_for_its_global_version() {
    let m = Machine::new();
    let home = m.home();
    m.install(".pyenv/versions/3.12.4");
    m.install(".pyenv/versions/3.11.9");
    touch(&home.join(".pyenv/shims/python3"));
    touch(&home.join(".pyenv/shims/python"));
    let sys = m.install("usr");
    fs::write(home.join(".pyenv/version"), "3.11.9\n").unwrap();
    let env = m.env(path_of(&[home.join(".pyenv/shims"), sys.join("bin")]));
    let root = m.workspace();
    let found = discover_in(&root, &env);
    let usr = sys.join("bin/python3");
    assert_eq!(keys(&found), ["pyenv:3.11.9", "pyenv:3.12.4", &key(&usr)]);
    assert_eq!(found.detected.as_deref(), Some("pyenv:3.11.9"));
    assert_eq!(found.reason.as_deref(), Some("pyenv global"));
    fs::write(home.join(".pyenv/version"), "system\n").unwrap();
    let found = discover_in(&root, &env);
    assert_eq!(found.detected, Some(key(&usr)));
    assert_eq!(found.reason.as_deref(), Some("PATH"));
}

/// pyenv-win's shims are batch files (`shims\python.bat`, and a shell
/// script `python` beside it): first on PATH they stand for its global
/// version, and neither is listed nor run.
#[cfg(windows)]
#[test]
fn pyenv_wins_batch_shims_stand_for_its_global_version() {
    let m = Machine::new();
    let home = m.home();
    m.install(".pyenv/versions/3.12.4");
    m.install(".pyenv/versions/3.11.9");
    let shims = home.join(".pyenv/shims");
    for name in ["python", "python.bat", "python3", "python3.bat"] {
        touch(&shims.join(name));
    }
    fs::write(home.join(".pyenv/version"), "3.11.9\n").unwrap();
    let org = m.install("Programs/Python/Python313");
    let env = Env {
        installs: vec![home.join("Programs/Python")],
        ..m.env(path_of(&[shims.clone(), org.clone()]))
    };
    let root = m.workspace();
    let found = discover_in(&root, &env);
    assert_eq!(
        keys(&found),
        ["pyenv:3.11.9", "pyenv:3.12.4", "python.org:Python313"]
    );
    assert_eq!(found.detected.as_deref(), Some("pyenv:3.11.9"));
    assert_eq!(found.reason.as_deref(), Some("pyenv global"));
    // Without the shims, python.org's install on PATH is the one, found
    // by its folder.
    let env = Env {
        path: path_of(std::slice::from_ref(&org)),
        ..env
    };
    let found = discover_in(&root, &env);
    assert_eq!(found.detected.as_deref(), Some("python.org:Python313"));
    assert_eq!(found.reason.as_deref(), Some("PATH"));
}

/// python.org's installs (and the Python install manager's) are found in
/// their folders whether or not they are on PATH; a folder of another
/// name, or one without `python.exe`, is none.
#[test]
fn windows_installs_are_found_in_their_folders() {
    let m = Machine::new();
    let home = m.home();
    let user = home.join("Programs/Python");
    let py312 = user.join("Python312");
    touch(&py312.join("python.exe"));
    touch(&py312.join("Scripts").join("pip.exe"));
    touch(&user.join("Python311-32").join("python.exe"));
    fs::create_dir_all(user.join("Launcher")).unwrap();
    fs::create_dir_all(user.join("Python310")).unwrap();
    let manager = home.join("Python");
    touch(&manager.join("pythoncore-3.14-64").join("python.exe"));
    let env = Env {
        installs: vec![user, manager],
        ..m.env(None)
    };
    let found = discover_in(&m.workspace(), &env);
    assert_eq!(
        keys(&found),
        [
            "python.org:Python311-32",
            "python.org:Python312",
            "python.org:pythoncore-3.14-64"
        ]
    );
    let t = found.find("python.org:Python312").unwrap();
    assert_eq!(t.tag.as_deref(), Some("python.org"));
    assert_eq!(t.short, "Python312");
    assert_eq!(t.version, None, "known once it is asked");
    assert_eq!(t.tool("python"), Some(py312.join("python.exe").as_path()));
    assert!(t.env.is_empty(), "a base interpreter sets no variable");
    if cfg!(windows) {
        assert_eq!(t.path, vec![py312.clone(), py312.join("Scripts")]);
        assert!(t.tool("pip").is_some());
    }
}

/// uv on Windows keeps its interpreters in `%APPDATA%\uv\python`, or
/// under its older `data` folder while that is there.
#[test]
fn uvs_windows_folder_follows_its_data_folder() {
    let m = Machine::new();
    let uv = m.home().join("uv");
    assert_eq!(uv_windows_python(&uv), uv.join("python"));
    fs::create_dir_all(uv.join("data")).unwrap();
    assert_eq!(uv_windows_python(&uv), uv.join("data").join("python"));
}

/// What discovery says: the key detected, why, and what is missing.
type Detected = (String, String, Option<String>);

#[test]
fn a_python_version_pin_picks_what_it_names() {
    let m = Machine::new();
    m.install(".pyenv/versions/3.12.4");
    m.install(".pyenv/versions/3.11.9");
    m.install(".pyenv/versions/pypy3.10-7.3.17");
    m.venv(".pyenv/versions/myenv", "3.12.4");
    m.install("uv/python/cpython-3.12.7-linux-x86_64-gnu");
    let sys = m.install("usr");
    let usr = key(&install_python(&sys));
    let env = m.env(path_of(&[install_python(&sys)
        .parent()
        .unwrap()
        .to_path_buf()]));
    let root = m.workspace();
    let app = root.join("app");
    fs::create_dir_all(&app).unwrap();
    let pinned_venv = m.venv("work/envs/x", "3.13.1");
    let detected = |text: &str| {
        // The pin is read from the workspace's folder up.
        fs::write(root.join(".python-version"), text).unwrap();
        let found = discover_in(&app, &env);
        (
            found.detected.unwrap(),
            found.reason.unwrap(),
            found.missing,
        )
    };
    let pin = |key: &str| (key.to_string(), ".python-version".to_string(), None);
    let uv = "uv:cpython-3.12.7-linux-x86_64-gnu";
    let table: &[(&str, Detected)] = &[
        // PATH's version is not known yet: the highest that matches.
        ("3.12\n", pin(uv)),
        ("3.12.4\n", pin("pyenv:3.12.4")),
        ("# ours\n3.11 # trailing\n", pin("pyenv:3.11.9")),
        ("cpython@3.12.4\n", pin("pyenv:3.12.4")),
        ("python3.11\n", pin("pyenv:3.11.9")),
        ("cpython-3.12.7-linux-x86_64-gnu\n", pin(uv)),
        ("pypy3.10-7.3.17\n", pin("pyenv:pypy3.10-7.3.17")),
        ("pypy@3.10\n", pin("pyenv:pypy3.10-7.3.17")),
        (">=3.12.5\n", pin(uv)),
        ("myenv\n", pin("pyenv:myenv")),
        ("system\n", pin(&usr)),
        ("./envs/x\n", pin(&key(&pinned_venv))),
        // A version nothing has, while PATH's is unknown: not missing yet.
        ("3.9\n", (usr.clone(), "PATH".into(), None)),
        // A bare version is CPython's: PyPy's 3.10 does not answer it.
        ("3.10\n", (usr.clone(), "PATH".into(), None)),
        // A name nothing has is missing at once.
        (
            "nosuchenv\n",
            (
                usr.clone(),
                ".python-version".into(),
                Some("nosuchenv".into()),
            ),
        ),
    ];
    for (text, expected) in table {
        assert_eq!(&detected(text), expected, "{text:?}");
    }
    // With PATH's version known, a version nothing has is missing, and
    // the install line is uv's and pyenv's.
    fs::write(root.join(".python-version"), "3.9\n").unwrap();
    let mut found = discover_in(&app, &env);
    for t in &mut found.toolchains {
        if t.key == usr {
            t.version = Some("3.13.1".into());
        }
    }
    let keys_on_path = path_keys(&found, &env);
    detect(&mut found, &app, &keys_on_path);
    assert_eq!(found.detected, Some(usr.clone()));
    assert_eq!(found.missing.as_deref(), Some("3.9"));
    assert_eq!(found.reason.as_deref(), Some(".python-version"));
    // PATH's own version satisfies a pin: PATH's, by the file.
    fs::write(root.join(".python-version"), "3.13\n").unwrap();
    detect(&mut found, &app, &keys_on_path);
    assert_eq!(found.detected, Some(usr.clone()));
    assert_eq!(found.reason.as_deref(), Some(".python-version"));
    assert_eq!(found.missing, None);
    // The workspace's own environment wins over any pin.
    let dot = m.venv("work/app/.venv", "3.10.2");
    fs::write(root.join(".python-version"), "3.12\n").unwrap();
    let found = discover_in(&app, &env);
    assert_eq!(found.detected, Some(key(&dot)));
    assert_eq!(found.reason.as_deref(), Some(".venv"));
}

#[test]
fn requires_python_is_matched_after_the_pin() {
    let m = Machine::new();
    m.install(".pyenv/versions/3.10.14");
    m.install(".pyenv/versions/3.11.9");
    m.install(".pyenv/versions/3.12.4");
    m.install("uv/python/cpython-3.13.1-linux-x86_64-gnu");
    let root = m.workspace();
    fs::write(
        root.join("pyproject.toml"),
        "[build-system]\nrequires = [\"hatchling\"]\n\n[project]\nname = \"x\"\nrequires-python = \">=3.11,<3.13\" # ours\n",
    )
    .unwrap();
    assert_eq!(requires_python(&root).as_deref(), Some(">=3.11,<3.13"));
    // No interpreter on PATH: the highest that satisfies.
    let found = discover_in(&root, &m.env(None));
    assert_eq!(found.detected.as_deref(), Some("pyenv:3.12.4"));
    assert_eq!(found.reason.as_deref(), Some(REQUIRES));
    // PATH's, its version unknown, stays until it is known.
    let sys = m.install("usr");
    let usr = key(&install_python(&sys));
    let env = m.env(path_of(&[install_python(&sys)
        .parent()
        .unwrap()
        .to_path_buf()]));
    let mut found = discover_in(&root, &env);
    assert_eq!(found.detected, Some(usr.clone()));
    assert_eq!(found.reason.as_deref(), Some("PATH"));
    let known = |found: &mut Discovery, version: &str| {
        for t in &mut found.toolchains {
            if t.key == usr {
                t.version = Some(version.into());
            }
        }
        let keys_on_path = path_keys(found, &env);
        detect(found, &root, &keys_on_path);
    };
    known(&mut found, "3.10.0");
    assert_eq!(found.detected.as_deref(), Some("pyenv:3.12.4"));
    assert_eq!(found.reason.as_deref(), Some(REQUIRES));
    known(&mut found, "3.12.1");
    assert_eq!(found.detected, Some(usr.clone()));
    assert_eq!(found.reason.as_deref(), Some("PATH"));
    // Nothing satisfies: PATH's stays and the range is what is missing.
    fs::write(
        root.join("pyproject.toml"),
        "[project]\nrequires-python = '>=3.14'\n",
    )
    .unwrap();
    known(&mut found, "3.12.1");
    assert_eq!(found.detected, Some(usr.clone()));
    assert_eq!(found.missing.as_deref(), Some(">=3.14"));
    assert_eq!(found.reason.as_deref(), Some(REQUIRES));
    assert_eq!((KIND.install)(">=3.14"), "uv python install '>=3.14'");
    // A pin comes first.
    fs::write(root.join(".python-version"), "3.10\n").unwrap();
    known(&mut found, "3.12.1");
    assert_eq!(found.detected.as_deref(), Some("pyenv:3.10.14"));
    assert_eq!(found.reason.as_deref(), Some(".python-version"));
}

#[test]
fn the_pyproject_reader_takes_the_project_tables_string() {
    let table: &[(&str, Option<&str>)] = &[
        ("[project]\nrequires-python = \">=3.10\"\n", Some(">=3.10")),
        ("[project]\nrequires-python='~=3.11'\n", Some("~=3.11")),
        (
            "[project]\n  \"requires-python\" = \" >=3.9 \"\n",
            Some(">=3.9"),
        ),
        ("[tool.poetry]\nrequires-python = \">=3.8\"\n", None),
        (
            "[project]\nname = \"a\"\n[tool.x]\nrequires-python = \">=3.8\"\n",
            None,
        ),
        ("[project]\nrequires-python = [\">=3.8\"]\n", None),
        ("requires-python = \">=3.8\"\n", None),
    ];
    for (text, expected) in table {
        assert_eq!(
            toml_string(text, "project", "requires-python").as_deref(),
            *expected,
            "{text:?}"
        );
    }
}

#[test]
fn a_pin_is_read_as_pyenv_and_uv_read_it() {
    let base = Path::new("/w");
    let version = |implementation: Option<&str>, specs: &str| Request::Version {
        implementation: implementation.map(str::to_string),
        specs: Specifiers::parse(specs).unwrap(),
    };
    let cpython = Some("cpython");
    let table: Vec<(&str, Request)> = vec![
        ("3.12", version(cpython, "==3.12.*")),
        ("3.12.4", version(cpython, "==3.12.4.*")),
        ("3.13t", version(cpython, "==3.13.*")),
        ("3.13.0rc1", version(cpython, "==3.13.0rc1")),
        ("cpython@3.12", version(cpython, "==3.12.*")),
        (
            "cpython-3.12.4-linux-x86_64-gnu",
            version(cpython, "==3.12.4.*"),
        ),
        ("python3.11", version(cpython, "==3.11.*")),
        ("pypy3.10", version(Some("pypy"), "==3.10.*")),
        ("pypy@3.10", version(Some("pypy"), "==3.10.*")),
        ("graalpy-24", version(Some("graalpy"), "==24.*")),
        (">=3.11,<3.13", version(None, ">=3.11,<3.13")),
        ("system", Request::System),
        ("myenv", Request::Name("myenv".into())),
        (
            "miniconda3-latest",
            Request::Name("miniconda3-latest".into()),
        ),
        ("./envs/x", Request::Path(PathBuf::from("/w/envs/x"))),
        (
            "/opt/py/bin/python3",
            Request::Path(PathBuf::from("/opt/py/bin/python3")),
        ),
    ];
    for (text, expected) in table {
        let read = Request::parse(text, base);
        // Specifiers compare by their clauses' operators and versions.
        match (&read, &expected) {
            (
                Request::Version {
                    implementation: a,
                    specs: sa,
                },
                Request::Version {
                    implementation: b,
                    specs: sb,
                },
            ) => {
                assert_eq!(a, b, "{text}");
                let clauses = |s: &Specifiers| {
                    s.0.iter()
                        .map(|c| (c.op, c.version.clone()))
                        .collect::<Vec<_>>()
                };
                assert_eq!(clauses(sa), clauses(sb), "{text}");
            }
            _ => assert_eq!(read, expected, "{text}"),
        }
    }
}

#[test]
fn a_folder_a_program_or_a_prefix_names_a_toolchain() {
    let m = Machine::new();
    let venv = m.venv("projects/a/.venv", "3.12.4");
    let by_dir = from_folder(&venv).unwrap();
    assert_eq!(by_dir.key, key(&venv));
    assert_eq!(by_dir.version.as_deref(), Some("3.12.4"));
    assert!(by_dir.env.iter().any(|(k, _)| k == "VIRTUAL_ENV"));
    assert_eq!(from_folder(&venv_bin(&venv)).unwrap().key, by_dir.key);
    // The venv's own program: the venv, though the program is a link to
    // its base interpreter.
    let program = from_folder(&install_python_of_venv(&venv)).unwrap();
    assert_eq!(program.key, by_dir.key);
    assert_eq!(program.env, by_dir.env);
    // A conda prefix.
    let conda = m.conda("opt/conda-env", "3.11.5");
    let t = from_folder(&conda).unwrap();
    assert!(t.env.iter().any(|(k, _)| k == "CONDA_PREFIX"));
    assert_eq!(t.version.as_deref(), Some("3.11.5"));
    // An installation's prefix: its own `bin` first, its version from the
    // name when the name has one.
    let prefix = m.install("opt/python-3.12.4");
    let t = from_folder(&prefix).unwrap();
    assert_eq!(t.key, key(&prefix));
    assert_eq!(t.version.as_deref(), Some("3.12.4"));
    assert_eq!(t.path.len(), 1);
    assert!(t.tool("pip3").is_some());
    if cfg!(unix) {
        assert_eq!(from_folder(&prefix.join("bin")).unwrap().key, t.key);
    }
    // A base interpreter by its file: no PATH, its names mapped to it.
    let file = install_python(&m.install("opt/other"));
    let t = from_folder(&file).unwrap();
    assert_eq!(t.key, key(&file));
    assert!(t.path.is_empty() && t.env.is_empty());
    assert_eq!(t.tool("python"), Some(file.as_path()));
    // A shared prefix's `bin` is never put first.
    assert!(shared_prefix(Path::new("/usr")) && shared_prefix(Path::new("/usr/local")));
    assert!(!shared_prefix(Path::new("/opt/python-3.12")));
    // No interpreter there.
    assert!(from_folder(&m.home()).is_none());
    assert!(from_folder(&m.home().join("gone")).is_none());
    // A kind's own discovery with a chosen folder added to it.
    let found = KIND.discover_with(&m.workspace(), Some(&by_dir.key));
    assert!(found.find(&by_dir.key).is_some());
}

#[test]
fn the_install_line_fits_what_is_missing() {
    assert_eq!(
        (KIND.install)("3.12"),
        "uv python install 3.12 (or: pyenv install 3.12)"
    );
    assert_eq!(
        (KIND.install)(">=3.11,<3.13"),
        "uv python install '>=3.11,<3.13'"
    );
    let line = (KIND.install)("/w/envs/x/bin/python3");
    assert_eq!(
        line,
        format!("python3 -m venv {}", Path::new("/w/envs/x").display())
    );
}

#[test]
fn the_runtime_is_the_chosen_interpreter_and_its_environment() {
    let m = Machine::new();
    let venv = m.venv("work/.venv", "3.12.4");
    touch(&venv_bin(&venv).join(exe("ruff")));
    let sys = m.install("usr");
    let sys_bin = install_python(&sys).parent().unwrap().to_path_buf();
    let path = path_of(std::slice::from_ref(&sys_bin));
    // Nothing chosen: PATH's interpreter, no variable.
    let plain = runtime_with(&[], path.clone());
    assert_eq!(plain.python, install_python(&sys));
    assert!(plain.env.is_empty() && plain.toolchain.is_none());
    // Nothing anywhere: the bare name, for the spawn to fail on.
    assert_eq!(runtime_with(&[], None).python, PathBuf::from("python3"));
    // A shim before it is passed over.
    let shims = m.home().join("pyenv-root/shims");
    touch(&shims.join(exe("python3")));
    let shimmed = runtime_with(&[], path_of(&[shims, sys_bin.clone()]));
    assert_eq!(shimmed.python, install_python(&sys));

    let chosen = from_folder(&venv).unwrap();
    let rt = runtime_with(std::slice::from_ref(&chosen), path.clone());
    assert_eq!(rt.python, install_python_of_venv(&venv));
    assert_eq!(rt.toolchain, Some(key(&venv)));
    assert!(rt
        .env
        .contains(&("VIRTUAL_ENV".into(), venv.as_os_str().to_os_string())));
    let set = rt.env.iter().find(|(k, _)| k == "PATH").unwrap();
    let dirs: Vec<PathBuf> = std::env::split_paths(&set.1).collect();
    assert_eq!(dirs, vec![venv_bin(&venv), sys_bin.clone()]);
    // Every bare name the environment has goes to it.
    let ruff = crate::resolve_with(
        Path::new("ruff"),
        &["server"],
        std::slice::from_ref(&chosen),
        path.clone(),
    );
    assert_eq!(ruff.program, venv_bin(&venv).join(exe("ruff")));
    // A base interpreter with only `python3`: a bare `python` is it, and
    // PATH is left as it was.
    let base = from_folder(&install_python(&sys)).unwrap();
    let python = crate::resolve_with::<&str>(Path::new("python"), &[], &[base], path);
    assert_eq!(python.program, install_python(&sys));
    assert!(python.env.is_empty());
}

/// A shim is never run by the probe: it may install the interpreter a pin
/// names, unasked.
#[cfg(unix)]
#[test]
fn a_shim_is_never_run() {
    use std::os::unix::fs::PermissionsExt;
    let m = Machine::new();
    let shim = m.home().join(".pyenv/shims/python3");
    touch(&shim);
    fs::write(&shim, "#!/bin/sh\ntouch \"$0.ran\"\necho 3.99.0\n").unwrap();
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(is_shim(&shim));
    assert!(!is_shim(&m.home().join("usr/bin/python3")));
    assert!(is_shim(Path::new(
        "C:/Users/u/AppData/Local/Microsoft/WindowsApps/python.exe"
    )));
    let root = m.workspace();
    let mut found = Discovery {
        toolchains: vec![from_folder(&shim).unwrap()],
        ..Discovery::default()
    };
    probe_in(&root, &mut found, &m.env(None));
    assert!(!shim.with_extension("ran").exists());
    assert_eq!(found.toolchains[0].version, None);
    assert!(probe_program(&shim, &root).is_none());
}

/// The real `python3` on this machine's PATH: probed, a real venv made with
/// it (and with uv when uv is on PATH, offline), discovered, probed, and a
/// bare `python` started through the resolver in the workspace. Skipped
/// where there is none.
#[test]
fn a_real_interpreter_and_a_real_venv() {
    let real_path = std::env::var_os("PATH");
    let Some(python) = ["python3", "python"]
        .iter()
        .filter_map(|n| find_on(n, real_path.as_deref()))
        .find(|p| !is_shim(p))
    else {
        eprintln!("skipped: no python3 on PATH");
        return;
    };
    let m = Machine::new();
    let root = m.workspace();
    let said = probe_program(&python, &root).expect("python -I -c");
    assert!(Version::parse(&said.version).is_some(), "{said:?}");
    assert!(!said.implementation.is_empty());
    let venv = root.join(".venv");
    let made = std::process::Command::new(&python)
        .args(["-I", "-m", "venv", "--without-pip"])
        .arg(&venv)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );
    // Discovery reads its version from `pyvenv.cfg` alone.
    let env = Env {
        path: real_path.clone(),
        ..m.env(None)
    };
    let mut found = discover_in(&root, &env);
    assert_eq!(found.detected, Some(key(&venv)));
    let t = found.find(&key(&venv)).unwrap();
    assert_eq!(t.version.as_deref(), Some(said.version.as_str()));
    // The probe tells the venv from its base.
    let venv_python = t.tool("python").unwrap().to_path_buf();
    let in_venv = probe_program(&venv_python, &root).unwrap();
    assert!(in_venv.is_venv());
    assert_eq!(
        fs::canonicalize(&in_venv.prefix).unwrap(),
        fs::canonicalize(&venv).unwrap()
    );
    // PATH's interpreter is asked and the venv stays detected.
    probe_in(&root, &mut found, &env);
    assert_eq!(found.detected, Some(key(&venv)));
    assert!(found
        .toolchains
        .iter()
        .filter(|t| t.source == "PATH")
        .all(|t| t.version.is_some()));
    // A bare `python` in the workspace, through the resolver, is the
    // venv's, with its variable; a program in its `bin` is its own.
    let chosen = found.find(&key(&venv)).unwrap().clone();
    crate::activate(&root, KIND.id, Some(chosen));
    let out = crate::command(
        "python",
        &[
            "-I",
            "-c",
            "import os, sys; print(sys.prefix); print(os.environ.get('VIRTUAL_ENV', ''))",
        ],
        &root.join("src"),
    )
    .current_dir(&root)
    .output()
    .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let mut lines = text.lines();
    let prefix = PathBuf::from(lines.next().unwrap_or_default());
    assert_eq!(
        fs::canonicalize(prefix).unwrap(),
        fs::canonicalize(&venv).unwrap()
    );
    assert_eq!(lines.next(), Some(venv.display().to_string().as_str()));
    assert_eq!(interpreter(&root), Some(venv_python.clone()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let own = venv.join("bin/weep-project-tool");
        fs::write(&own, "#!/bin/sh\necho \"own $VIRTUAL_ENV\"\n").unwrap();
        fs::set_permissions(&own, fs::Permissions::from_mode(0o755)).unwrap();
        crate::activate(&root, KIND.id, from_folder(&venv));
        let none: [&str; 0] = [];
        let out = crate::command("weep-project-tool", &none, &root)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            format!("own {}", venv.display())
        );
    }
    crate::deactivate(&root);
    // The base interpreter chosen by its file: `python` is it even where
    // only `python3` exists.
    let base = m.home().join("base");
    fs::create_dir_all(&base).unwrap();
    crate::activate(&base, KIND.id, from_folder(&python));
    let out = crate::command(
        "python",
        &[
            "-I",
            "-c",
            "import sys; print(sys.prefix != sys.base_prefix)",
        ],
        &base,
    )
    .output()
    .unwrap();
    assert!(out.status.success());
    crate::deactivate(&base);

    // uv's venv, offline, with this interpreter: its `pyvenv.cfg` says
    // `version_info`, read the same way.
    let Some(uv) = find_on("uv", real_path.as_deref()) else {
        eprintln!("skipped uv's part: no uv on PATH");
        return;
    };
    let uv_root = m.home().join("uvwork");
    fs::create_dir_all(&uv_root).unwrap();
    let made = std::process::Command::new(uv)
        .args(["venv", "--offline", "--no-python-downloads", "--python"])
        .arg(&python)
        .arg(uv_root.join(".venv"))
        .env("UV_PYTHON_DOWNLOADS", "never")
        .env("UV_CACHE_DIR", m.home().join("uv-cache"))
        .env("UV_NO_CONFIG", "1")
        .env("HOME", m.home())
        .current_dir(&uv_root)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );
    let found = discover_in(&uv_root, &env);
    assert_eq!(found.detected, Some(key(&uv_root.join(".venv"))));
    let t = found.find(&key(&uv_root.join(".venv"))).unwrap();
    assert_eq!(t.version.as_deref(), Some(said.version.as_str()));
    let probed = probe_program(t.tool("python").unwrap(), &uv_root).unwrap();
    assert!(probed.is_venv());
}

/// The URL-safe base64 of a SHA-256's first `bytes`, eight characters, as
/// Poetry (32 bytes, the folder) and pipenv (6, the `Pipfile`) name an
/// environment.
fn tool_hash(text: &str, bytes: usize) -> String {
    use base64::Engine;
    use sha2::Digest;
    let digest = sha2::Sha256::digest(text.as_bytes());
    base64::engine::general_purpose::URL_SAFE
        .encode(&digest[..bytes])
        .chars()
        .take(8)
        .collect()
}

/// Poetry's environments are found by the hash of the project's folder in
/// its cache's `virtualenvs`, only where the project is Poetry's; the one
/// `envs.toml` names is detected for the workspace; an in-project `.venv`
/// comes first, as Poetry takes it first.
#[test]
fn poetrys_environments_are_found_by_the_projects_hash() {
    let m = Machine::new();
    let root = m.workspace();
    let hash = tool_hash(&root.display().to_string(), 32);
    let venvs = ".cache/pypoetry/virtualenvs";
    let older = m.venv(&format!("{venvs}/work-{hash}-py3.12"), "3.12.4");
    let newer = m.venv(&format!("{venvs}/work-{hash}-py3.13"), "3.13.1");
    // Another project's, by its hash.
    m.venv(&format!("{venvs}/work-AAAAAAAA-py3.13"), "3.13.1");
    let env = m.env(None);
    // No marker: nothing of Poetry's is looked for.
    fs::write(root.join("pyproject.toml"), "[project]\nname = \"work\"\n").unwrap();
    assert!(discover_in(&root, &env).toolchains.is_empty());
    fs::write(root.join("poetry.lock"), "").unwrap();
    let found = discover_in(&root, &env);
    assert_eq!(keys(&found), [key(&older), key(&newer)]);
    assert_eq!(found.detected, Some(key(&older)));
    assert_eq!(found.reason.as_deref(), Some("Poetry"));
    let t = found.find(&key(&older)).unwrap();
    assert_eq!(t.tag.as_deref(), Some("Poetry"));
    assert_eq!(t.project.as_deref(), Some(root.as_path()));
    assert_eq!(
        t.env,
        vec![("VIRTUAL_ENV".to_string(), older.display().to_string())]
    );
    // `envs.toml` names the one in use.
    fs::write(
        m.home().join(venvs).join("envs.toml"),
        format!("[work-{hash}]\nminor = \"3.13\"\npatch = \"3.13.1\"\n"),
    )
    .unwrap();
    let found = discover_in(&root, &env);
    assert_eq!(found.detected, Some(key(&newer)));
    // `POETRY_VIRTUALENVS_PATH` moves the folder.
    let moved = Env {
        poetry_virtualenvs: Some(m.home().join("elsewhere")),
        ..m.env(None)
    };
    assert!(discover_in(&root, &moved).detected.is_none());
    // The in-project environment wins, and says it is Poetry's.
    let dot = m.venv("work/.venv", "3.12.4");
    let found = discover_in(&root, &env);
    assert_eq!(found.detected, Some(key(&dot)));
    assert_eq!(
        found.find(&key(&dot)).unwrap().tag.as_deref(),
        Some("Poetry")
    );
}

/// pipenv's environment is found by the hash of the `Pipfile`'s path in
/// `WORKON_HOME`, or by what a `.venv` file names; a project one folder
/// down is the workspace's when it is the only one.
#[test]
fn pipenvs_environment_is_found_by_the_pipfiles_hash() {
    let m = Machine::new();
    let root = m.workspace();
    let api = root.join("api");
    fs::create_dir_all(&api).unwrap();
    let env = m.env(None);
    let hash = tool_hash(&api.join("Pipfile").display().to_string(), 6);
    let venv = m.venv(&format!(".local/share/virtualenvs/api-{hash}"), "3.11.9");
    assert!(discover_in(&root, &env).toolchains.is_empty());
    fs::write(api.join("Pipfile"), "[packages]\n").unwrap();
    let found = discover_in(&root, &env);
    assert_eq!(keys(&found), [key(&venv)]);
    assert_eq!(found.detected, Some(key(&venv)));
    let t = found.find(&key(&venv)).unwrap();
    assert_eq!(t.tag.as_deref(), Some("pipenv"));
    assert_eq!(t.project.as_deref(), Some(api.as_path()));
    // A `.venv` file names the environment by its name under WORKON_HOME.
    let named = m.venv(".local/share/virtualenvs/custom", "3.12.4");
    fs::write(api.join(".venv"), "custom\n").unwrap();
    assert_eq!(discover_in(&root, &env).detected, Some(key(&named)));
}

/// 2026-12-24: a root that is a project of its own is not given the
/// environment of the project one folder down (seen on 2026-12-22: the
/// root's Poetry environment deleted, the `api` folder's pipenv one
/// applied to the root). It stays in the list to be chosen.
#[test]
fn another_projects_environment_is_not_the_roots() {
    let m = Machine::new();
    let root = m.workspace();
    let api = root.join("api");
    fs::create_dir_all(&api).unwrap();
    fs::write(api.join("Pipfile"), "[packages]\n").unwrap();
    let hash = tool_hash(&api.join("Pipfile").display().to_string(), 6);
    let kept = m.venv(&format!(".local/share/virtualenvs/api-{hash}"), "3.11.9");
    let env = m.env(None);
    // The root no project: the one below is the workspace's, as before.
    assert_eq!(discover_in(&root, &env).detected, Some(key(&kept)));
    // A `pyproject.toml` that only configures a tool makes no project.
    fs::write(
        root.join("pyproject.toml"),
        "[tool.ruff]\nline-length = 100\n",
    )
    .unwrap();
    assert_eq!(discover_in(&root, &env).detected, Some(key(&kept)));
    // The root a Poetry project whose environment is gone: not the
    // `api` folder's.
    fs::write(
        root.join("pyproject.toml"),
        "[tool.poetry]\nname = \"work\"\n",
    )
    .unwrap();
    let found = discover_in(&root, &env);
    assert_eq!(keys(&found), [key(&kept)], "still offered");
    assert_eq!(found.detected, None);
    // The same for each way a root is a project, and for an in-project
    // environment below.
    fs::remove_file(root.join("pyproject.toml")).unwrap();
    let below = m.venv("work/api/.venv", "3.12.4");
    for (file, text) in [
        ("pyproject.toml", "[project]\nname = \"work\"\n"),
        ("requirements.txt", "requests\n"),
        ("setup.py", ""),
        ("Pipfile", "[packages]\n"),
        ("uv.lock", ""),
    ] {
        assert!(discover_in(&root, &env).detected.is_some(), "before {file}");
        fs::write(root.join(file), text).unwrap();
        let found = discover_in(&root, &env);
        assert_eq!(found.detected, None, "{file}");
        assert!(found.find(&key(&below)).is_some(), "{file}");
        fs::remove_file(root.join(file)).unwrap();
    }
    // The root's own environment is the root's whatever lies below.
    fs::write(root.join("pyproject.toml"), "[project]\nname = \"work\"\n").unwrap();
    let own = m.venv("work/.venv", "3.13.1");
    assert_eq!(discover_in(&root, &env).detected, Some(key(&own)));
}

/// PDM's `.pdm-python` names its environment; a uv workspace's member
/// gets the workspace's environment, which `uv run` would use.
#[test]
fn pdms_interpreter_and_a_uv_workspaces_environment() {
    let m = Machine::new();
    let root = m.workspace();
    let pdm_env = m.venv(".cache/pdm/venvs/work-x-3.12", "3.12.4");
    fs::write(
        root.join(".pdm-python"),
        install_python_of_venv(&pdm_env).display().to_string(),
    )
    .unwrap();
    let found = discover_in(&root, &m.env(None));
    assert_eq!(found.detected, Some(key(&pdm_env)));
    assert_eq!(found.reason.as_deref(), Some("PDM"));

    let top = m.home().join("mono");
    let member = top.join("packages/core");
    fs::create_dir_all(&member).unwrap();
    fs::write(
        top.join("pyproject.toml"),
        "[project]\nname = \"mono\"\n\n[tool.uv.workspace]\nmembers = [\"packages/*\"]\n",
    )
    .unwrap();
    let shared = m.venv("mono/.venv", "3.13.1");
    // Not a project: no workspace's environment.
    assert!(discover_in(&member, &m.env(None)).detected.is_none());
    fs::write(
        member.join("pyproject.toml"),
        "[project]\nname = \"core\"\n",
    )
    .unwrap();
    let found = discover_in(&member, &m.env(None));
    assert_eq!(found.detected, Some(key(&shared)));
    assert_eq!(found.reason.as_deref(), Some("uv workspace"));
    assert_eq!(
        found.find(&key(&shared)).unwrap().tag.as_deref(),
        Some("uv")
    );
    // An excluded folder is no member.
    fs::write(
        top.join("pyproject.toml"),
        "[tool.uv.workspace]\nmembers = [\"packages/*\"]\nexclude = [\"packages/core\"]\n",
    )
    .unwrap();
    assert!(discover_in(&member, &m.env(None)).detected.is_none());
}

/// Each row says what it is beside its version and path.
#[test]
fn every_row_has_its_tag() {
    let m = Machine::new();
    let root = m.workspace();
    let dot = m.venv("work/.venv", "3.12.4");
    let uv = m.venv_with(
        "work/backend/.venv",
        "home = /x\nuv = 0.11.21\nversion_info = 3.12.4\n",
    );
    m.install(".pyenv/versions/3.11.9");
    m.install("uv/python/cpython-3.13.1-linux-x86_64-gnu");
    m.conda("miniconda3", "3.12.4");
    m.conda("miniconda3/envs/sci", "3.11.9");
    let bin = m.home().join("usr/bin");
    touch(&bin.join(exe("python3")));
    let found = discover_in(&root, &m.env(path_of(std::slice::from_ref(&bin))));
    let tag = |k: &str| found.find(k).and_then(|t| t.tag.clone());
    assert_eq!(tag(&key(&dot)).as_deref(), Some("venv"));
    assert_eq!(tag(&key(&uv)).as_deref(), Some("uv"));
    assert_eq!(tag("pyenv:3.11.9").as_deref(), Some("pyenv 3.11.9"));
    assert_eq!(
        tag("uv:cpython-3.13.1-linux-x86_64-gnu").as_deref(),
        Some("uv managed")
    );
    assert_eq!(tag("conda:base").as_deref(), Some("conda: base"));
    assert_eq!(tag("conda:sci").as_deref(), Some("conda: sci"));
    assert_eq!(
        tag(&key(&bin.join(exe("python3")))).as_deref(),
        Some("system")
    );
}

/// Fleet's `conda.executable` names conda's install, as `CONDA_EXE` does.
#[test]
fn condas_executable_key_names_its_install() {
    let m = Machine::new();
    let install = m.conda("opt/forge", "3.12.4");
    m.conda("opt/forge/envs/ml", "3.11.9");
    let conda = install.join("bin").join(exe("conda"));
    touch(&conda);
    let before = crate::program_setting("conda");
    crate::set_programs(vec![("conda".into(), conda.clone())]);
    let env = Env::from_process();
    crate::set_programs(
        before
            .map(|p| vec![("conda".into(), p)])
            .unwrap_or_default(),
    );
    assert_eq!(env.conda_installs.first(), Some(&install));
    let env = Env {
        conda_installs: vec![install.clone()],
        ..m.env(None)
    };
    let found = discover_in(&m.workspace(), &env);
    assert!(found.find("conda:ml").is_some());
}

/// Poetry, pipenv and Hatch asked for a project's environment, against the
/// real tools when they are on `PATH` (`nix-shell -p poetry pipenv hatch
/// python3`):
/// each makes one with this machine's interpreter, offline, into folders
/// of the test's own (their homes, caches and `WORKON_HOME` pointed
/// there), and discovery finds it from files and the probe from the tool.
/// A project without the marker asks neither. Skipped without them.
#[test]
fn poetry_pipenv_and_hatch_asked_for_their_environments() {
    let real_path = std::env::var_os("PATH");
    let Some(python) = ["python3", "python"]
        .iter()
        .filter_map(|n| find_on(n, real_path.as_deref()))
        .find(|p| !is_shim(p))
    else {
        eprintln!("skipped: no python3 on PATH");
        return;
    };
    let m = Machine::new();
    let home = m.home();
    let vars: Vec<(String, String)> = [
        ("HOME", home.clone()),
        ("XDG_CACHE_HOME", home.join(".cache")),
        ("XDG_DATA_HOME", home.join(".local/share")),
        ("XDG_CONFIG_HOME", home.join(".config")),
        ("WORKON_HOME", home.join(".local/share/virtualenvs")),
        ("POETRY_CONFIG_DIR", home.join(".config/pypoetry")),
        ("POETRY_CACHE_DIR", home.join(".cache/pypoetry")),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.display().to_string()))
    .chain(
        [
            // Nothing is fetched: virtualenv's seed wheels stay its own,
            // no index is asked, pipenv writes no lock.
            ("VIRTUALENV_NO_PERIODIC_UPDATE", "1"),
            ("PIP_NO_INDEX", "1"),
            ("PIPENV_SKIP_LOCK", "1"),
            ("PIPENV_YES", "1"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string())),
    )
    .collect();
    let env = Env {
        path: real_path.clone(),
        tool_vars: vars.clone(),
        ..m.env(None)
    };
    let make = |program: &Path, args: &[&str], dir: &Path| {
        let out = std::process::Command::new(program)
            .args(args)
            .current_dir(dir)
            .env_remove("VIRTUAL_ENV")
            .envs(vars.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    let python = python.display().to_string();
    let mut ran = false;
    if let Some(poetry) = find_on("poetry", real_path.as_deref()) {
        ran = true;
        let root = home.join("poetry-project");
        fs::create_dir_all(&root).unwrap();
        // Before the marker nothing is asked: no answer, nothing made.
        assert!(managers::asked(&root, &env).is_empty());
        fs::write(
            root.join("pyproject.toml"),
            "[tool.poetry]\nname = \"Demo Project\"\nversion = \"0.1.0\"\ndescription = \"\"\nauthors = []\npackage-mode = false\n\n[tool.poetry.dependencies]\npython = \">=3.8\"\n",
        )
        .unwrap();
        // The project has no environment yet: none, and none made.
        assert!(managers::asked(&root, &env).is_empty());
        assert!(!home
            .join(".cache/pypoetry/virtualenvs")
            .join("envs.toml")
            .exists());
        make(&poetry, &["env", "use", &python], &root);
        let asked = managers::asked(&root, &env);
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].tag.as_deref(), Some("Poetry"));
        let prefix = asked[0].home.clone().unwrap();
        assert!(prefix.starts_with(home.join(".cache/pypoetry/virtualenvs")));
        // Files alone find the same folder, detected for the workspace.
        let env_files = Env {
            poetry_cache: Some(home.join(".cache/pypoetry")),
            ..env.clone()
        };
        let found = discover_in(&root, &env_files);
        assert_eq!(found.detected, Some(key(&prefix)));
        // The probe asks Poetry and keeps the one row.
        let mut probed = found.clone();
        probe_in(&root, &mut probed, &env_files);
        assert_eq!(
            probed
                .toolchains
                .iter()
                .filter(|t| t.home.as_deref() == Some(prefix.as_path()))
                .count(),
            1
        );
        assert!(probed.find(&key(&prefix)).unwrap().version.is_some());
    } else {
        eprintln!("skipped Poetry's part: no poetry on PATH");
    }
    if let Some(pipenv) = find_on("pipenv", real_path.as_deref()) {
        ran = true;
        let root = home.join("pipenv-project");
        fs::create_dir_all(&root).unwrap();
        assert!(managers::asked(&root, &env).is_empty());
        fs::write(root.join("Pipfile"), "[packages]\n\n[requires]\n").unwrap();
        assert!(managers::asked(&root, &env).is_empty());
        make(&pipenv, &["--python", &python], &root);
        let asked = managers::asked(&root, &env);
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].tag.as_deref(), Some("pipenv"));
        let prefix = asked[0].home.clone().unwrap();
        assert!(prefix.starts_with(home.join(".local/share/virtualenvs")));
        let found = discover_in(&root, &env);
        assert_eq!(found.detected, Some(key(&prefix)));
    } else {
        eprintln!("skipped pipenv's part: no pipenv on PATH");
    }
    // Hatch names its environment's folder whether or not it is there:
    // nothing is taken (or made) until it is, and then it is Hatch's.
    if let Some(hatch) = find_on("hatch", real_path.as_deref()) {
        ran = true;
        let root = home.join("hatch-project");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("pyproject.toml"),
            "[project]\nname = \"hdemo\"\nversion = \"0.1\"\n\n[tool.hatch.envs.default]\n",
        )
        .unwrap();
        assert!(managers::asked(&root, &env).is_empty());
        assert!(!home.join(".local/share/hatch/env").exists());
        let out = std::process::Command::new(&hatch)
            .args(["env", "find", "default"])
            .current_dir(&root)
            .envs(vars.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let folder = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        make(
            Path::new(&python),
            &[
                "-I",
                "-m",
                "venv",
                "--without-pip",
                &folder.display().to_string(),
            ],
            &root,
        );
        let asked = managers::asked(&root, &env);
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].tag.as_deref(), Some("Hatch"));
        assert_eq!(asked[0].home.as_deref(), Some(folder.as_path()));
    } else {
        eprintln!("skipped Hatch's part: no hatch on PATH");
    }
    if !ran {
        eprintln!("skipped: neither poetry, pipenv nor hatch on PATH");
    }
}

/// Apple's `/usr/bin/python3` is run only with the developer tools' Python
/// behind it: without, it asks on the screen to install them.
#[test]
fn apples_stub_is_passed_over_without_the_developer_tools() {
    let m = Machine::new();
    let apple = Path::new("/usr/bin/python3");
    let tools = m.home().join("CommandLineTools");
    let folders = [m.home().join("Xcode"), tools.clone()];
    assert!(apple_stub(apple, &folders));
    assert!(apple_stub(apple, &[]));
    touch(&tools.join("usr/bin/python3"));
    assert!(!apple_stub(apple, &folders));
    // Another program is none, whatever is installed.
    assert!(!apple_stub(Path::new("/usr/local/bin/python3"), &[]));
}

/// python.org's framework and Homebrew's kegs are listed with neither on
/// `PATH`, and once with one there.
#[cfg(unix)]
#[test]
fn python_orgs_framework_and_homebrews_kegs_are_found() {
    use std::os::unix::fs::symlink;
    let m = Machine::new();
    let root = m.workspace();
    let versions = m.home().join("Python.framework/Versions");
    for minor in ["3.9", "3.13"] {
        touch(
            &versions
                .join(minor)
                .join("bin")
                .join(format!("python{minor}")),
        );
        touch(&versions.join(minor).join("bin/python3"));
    }
    symlink("3.13", versions.join("Current")).unwrap();
    let keg = m.home().join("Cellar/python@3.12/3.12.9");
    touch(&keg.join("bin/python3.12"));
    touch(&keg.join("bin/pip3.12"));
    touch(&keg.join("libexec/bin/pip"));
    symlink("../../bin/python3.12", keg.join("libexec/bin/python3")).unwrap();
    let opt = m.home().join("opt");
    fs::create_dir_all(&opt).unwrap();
    for name in ["python@3.12", "python3", "python"] {
        symlink(&keg, opt.join(name)).unwrap();
    }
    // Homebrew's own `bin`, on `PATH` in a terminal.
    let brew = m.home().join("homebrew/bin");
    fs::create_dir_all(&brew).unwrap();
    symlink(keg.join("bin/python3.12"), brew.join("python3.12")).unwrap();
    for path in [None, path_of(&[brew])] {
        let env = Env {
            frameworks: vec![versions.clone()],
            homebrew: vec![opt.clone(), m.home().join("absent")],
            ..m.env(path)
        };
        let found = discover_in(&root, &env);
        assert_eq!(
            keys(&found),
            ["python.org:3.9", "python.org:3.13", "homebrew:python@3.12"]
        );
        let org = found.find("python.org:3.13").unwrap();
        assert_eq!(org.path, [versions.join("3.13/bin")]);
        assert_eq!(org.version, None);
        let brewed = found.find("homebrew:python@3.12").unwrap();
        let prefix = opt.join("python@3.12");
        assert_eq!(
            brewed.path,
            [prefix.join("libexec/bin"), prefix.join("bin")]
        );
        let python = prefix.join("bin/python3.12");
        for name in ["python", "python3", "python3.12"] {
            assert_eq!(brewed.tool(name), Some(python.as_path()), "{name}");
        }
        let pip = prefix.join("libexec/bin/pip");
        assert_eq!(brewed.tool("pip"), Some(pip.as_path()));
    }
}
