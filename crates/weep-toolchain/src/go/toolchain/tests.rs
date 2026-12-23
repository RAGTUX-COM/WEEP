use super::*;

/// A fake GOROOT: `bin/go`, `bin/gofmt`, `VERSION`, `pkg/tool/linux_amd64`.
fn goroot_at(root: &Path, version: &str) {
    std::fs::create_dir_all(root.join("bin")).unwrap();
    std::fs::create_dir_all(root.join("pkg/tool/linux_amd64")).unwrap();
    std::fs::write(root.join("bin").join(exe("go")), "").unwrap();
    std::fs::write(root.join("bin").join(exe("gofmt")), "").unwrap();
    std::fs::write(
        root.join("VERSION"),
        format!("{version}\ntime 2026-10-19T22:20:36Z\n"),
    )
    .unwrap();
}

fn canonical(p: &Path) -> String {
    real_path(p).unwrap().display().to_string()
}

fn v(text: &str) -> GoVersion {
    GoVersion::parse(text).unwrap()
}

#[test]
fn go_versions_order_as_the_go_command_orders_them() {
    assert!(v("1.21") < v("1.21rc1"));
    assert!(v("1.21beta2") < v("1.21rc1"));
    assert!(v("1.21rc2") < v("1.21.0"));
    assert!(v("go1.21.0") < v("go1.21.10"));
    assert!(v("1.9.9") < v("1.10"));
    assert_eq!(v("go1.26.10 linux/amd64"), v("1.26.10"));
    assert_eq!(v("go1.26.10-X:nodwarf5").to_string(), "go1.26.10");
    assert_eq!(v("1.99").to_string(), "go1.99");
    assert_eq!(v("1.22rc1").to_string(), "go1.22rc1");
    assert!(GoVersion::parse("devel +abc").is_none());
    assert!(GoVersion::parse("go").is_none());
    assert_eq!(
        install("go1.27"),
        "go install golang.org/dl/go1.27.0@latest && go1.27.0 download"
    );
    assert_eq!(
        install("go1.27.1"),
        "go install golang.org/dl/go1.27.1@latest && go1.27.1 download"
    );
}

#[test]
fn a_goroot_says_its_version_and_platform_from_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("go");
    goroot_at(&root, "go1.26.10");
    assert_eq!(version_in(&root).as_deref(), Some("go1.26.10 linux/amd64"));
    let t = from_folder(&root).unwrap();
    assert_eq!(t.key, canonical(&root));
    assert_eq!(t.label(), "Go go1.26.10 linux/amd64");
    assert!(t.name.starts_with("go1.26.10 ("));
    let bin = Path::new(&t.key).join("bin");
    assert_eq!(t.tool("go"), Some(bin.join(exe("go")).as_path()));
    assert_eq!(t.tool("gofmt"), Some(bin.join(exe("gofmt")).as_path()));
    assert_eq!(t.path, vec![bin.clone()]);
    assert!(t.env.contains(&("GOROOT".into(), t.key.clone())));
    assert!(t.env.contains(&("GOTOOLCHAIN".into(), "local".into())));
    // Named by its `go` too; a folder without one is none.
    assert_eq!(from_folder(&bin.join(exe("go"))).unwrap().key, t.key);
    assert!(from_folder(dir.path()).is_none());
    assert!(from_folder(&dir.path().join("none")).is_none());
}

/// Every place a Go is found, each once, PATH's first.
#[test]
fn gos_are_found_on_path_in_goroot_the_usual_folders_sdk_and_the_module_cache() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (store, custom, usual, home) = (
        d.join("store/go-1.26.10/share/go"),
        d.join("custom"),
        d.join("usr/local/go"),
        d.join("home"),
    );
    goroot_at(&store, "go1.26.10");
    goroot_at(&custom, "go1.25.4");
    goroot_at(&usual, "go1.24.0");
    goroot_at(&home.join("sdk/go1.22.5"), "go1.22.5");
    let cache = home.join("go/pkg/mod");
    goroot_at(
        &cache.join("golang.org/toolchain@v0.0.1-go1.27.1.linux-amd64"),
        "go1.27.1",
    );
    // A `bin/go` that is no GOROOT's (a wrapper) is skipped.
    std::fs::create_dir_all(d.join("wrapper/bin")).unwrap();
    std::fs::write(d.join("wrapper/bin/go"), "").unwrap();
    let bin = d.join("profile/bin");
    std::fs::create_dir_all(&bin).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(store.join("bin/go"), bin.join("go")).unwrap();
    let env = Env {
        path: Some(bin.clone().into_os_string()),
        goroot: Some(custom.clone()),
        home: Some(home.clone()),
        modcache: Some(cache.clone()),
        // The PATH's again, found once.
        folders: vec![
            usual.clone(),
            store.clone(),
            d.join("absent"),
            d.join("wrapper"),
        ],
    };
    let ws = d.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let found = discover_in(&ws, &env);
    let seen: Vec<(String, &str)> = found
        .toolchains
        .iter()
        .map(|t| (t.version.clone().unwrap(), t.source.as_str()))
        .collect();
    #[cfg(unix)]
    {
        assert_eq!(
            seen,
            [
                ("go1.26.10 linux/amd64".into(), "PATH"),
                ("go1.25.4 linux/amd64".into(), "GOROOT"),
                ("go1.24.0 linux/amd64".into(), crate::tilde(&usual).as_str()),
                ("go1.22.5 linux/amd64".into(), "~/sdk"),
                ("go1.27.1 linux/amd64".into(), "module cache"),
            ]
        );
        assert_eq!(found.detected.as_deref(), Some(canonical(&store).as_str()));
        assert_eq!(found.reason.as_deref(), Some("PATH"));
        assert_eq!(found.missing, None);
    }
    let _ = seen;
    assert!(discover_in(&ws, &Env::default()).toolchains.is_empty());
}

/// Windows' places: `go.exe` in a GOROOT's `bin` on `PATH` (no link), the
/// MSI's `Program Files\Go` from `ProgramFiles`, `%USERPROFILE%\sdk\go*`;
/// each key and name in Windows' plain form, never `\\?\`.
#[cfg(windows)]
#[test]
fn gos_are_found_in_windows_places() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (on_path, program_files, home) = (d.join("tools/go"), d.join("pf"), d.join("home"));
    goroot_at(&on_path, "go1.26.1");
    goroot_at(&program_files.join("Go"), "go1.25.4");
    goroot_at(&home.join("sdk/go1.22.5"), "go1.22.5");
    let var = |name: &str| (name == "ProgramFiles").then(|| program_files.clone());
    let env = Env {
        path: Some(std::env::join_paths([d.join("none"), on_path.join("bin")]).unwrap()),
        home: Some(home.clone()),
        folders: usual_folders(&var),
        ..Env::default()
    };
    let found = discover_in(d, &env);
    let seen: Vec<(&str, &str)> = found
        .toolchains
        .iter()
        .map(|t| (t.version.as_deref().unwrap(), t.source.as_str()))
        .collect();
    assert_eq!(seen[0], ("go1.26.1 linux/amd64", "PATH"));
    assert_eq!(seen[1].0, "go1.25.4 linux/amd64");
    assert_eq!(seen[2], ("go1.22.5 linux/amd64", "~/sdk"));
    for t in &found.toolchains {
        assert!(!t.key.starts_with(r"\\?\"), "{}", t.key);
        assert!(!t.name.contains(r"\\?\"), "{}", t.name);
        assert!(t.env.iter().all(|(_, v)| !v.starts_with(r"\\?\")));
        assert!(t
            .path
            .iter()
            .all(|p| !p.to_string_lossy().starts_with(r"\\?\")));
    }
    assert_eq!(
        found.detected.as_deref(),
        Some(canonical(&on_path).as_str())
    );
    assert!(!canonical(&on_path).starts_with(r"\\?\"));
}

/// The MSI's install as this machine has it (skipped without one): found
/// in `Program Files\Go` by the process's own environment, its words
/// `go1.26.x windows/amd64` from its files, a `go.roots` entry naming the
/// folder or its `go.exe` the same toolchain.
#[cfg(windows)]
#[test]
fn the_real_msi_go_is_found_in_program_files() {
    let Some(pf) = std::env::var_os("ProgramFiles").map(PathBuf::from) else {
        return;
    };
    let root = pf.join("Go");
    if !is_root(&root) {
        eprintln!("skipped: no Go in {}", root.display());
        return;
    }
    let found = discover_in(Path::new("."), &Env::from_process());
    let key = root.display().to_string();
    let t = found
        .toolchains
        .iter()
        .find(|t| t.key.eq_ignore_ascii_case(&key))
        .unwrap_or_else(|| panic!("{key} among {:?}", found.toolchains));
    let version = t.version.as_deref().unwrap();
    assert!(
        version.starts_with("go1.") && version.ends_with(" windows/amd64"),
        "{version}"
    );
    assert_eq!(t.label(), format!("Go {version}"));
    assert_eq!(
        t.tool("go"),
        Some(root.join("bin").join("go.exe").as_path())
    );
    let entry = from_folder(&root).unwrap();
    assert_eq!(entry.key, t.key);
    assert_eq!(
        from_folder(&root.join("bin").join("go.exe")).unwrap().key,
        t.key
    );
}

#[test]
fn the_go_and_toolchain_lines_pick_the_go_that_meets_them() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (newest, older, oldest) = (d.join("a"), d.join("b"), d.join("c"));
    goroot_at(&newest, "go1.26.10");
    goroot_at(&older, "go1.25.4");
    goroot_at(&oldest, "go1.24.0");
    let ws = d.join("ws");
    std::fs::create_dir_all(ws.join("svc")).unwrap();
    // PATH's is the oldest here, so a pin moves the choice.
    let env = Env {
        goroot: Some(oldest.clone()),
        folders: vec![older.clone(), newest.clone()],
        ..Env::default()
    };
    let detected = |dir: &Path| {
        let found = discover_in(dir, &env);
        let key = found.detected.clone().unwrap();
        let version = found.find(&key).unwrap().version.clone().unwrap();
        (
            version.split(' ').next().unwrap().to_string(),
            found.reason.clone().unwrap(),
            found.missing.clone(),
        )
    };
    // No pin: the first found (GOROOT's).
    assert_eq!(detected(&ws), ("go1.24.0".into(), "found".into(), None));
    // `go 1.25`: the oldest that meets it.
    std::fs::write(ws.join("go.mod"), "module m\n\ngo 1.25\n").unwrap();
    assert_eq!(detected(&ws), ("go1.25.4".into(), "go.mod".into(), None));
    // `toolchain go1.26.10`: that one, exactly.
    std::fs::write(
        ws.join("go.mod"),
        "module m\n\ngo 1.24 // old\n\ntoolchain go1.26.10\n",
    )
    .unwrap();
    assert_eq!(detected(&ws), ("go1.26.10".into(), "go.mod".into(), None));
    // A folder below finds the module's file above it.
    assert_eq!(detected(&ws.join("svc")).0, "go1.26.10");
    // A `go.work` beside it comes first.
    std::fs::write(ws.join("go.work"), "go 1.25.0\n\nuse ./svc\n").unwrap();
    assert_eq!(
        detected(&ws.join("svc")),
        ("go1.25.4".into(), "go.work".into(), None)
    );
    // Nothing meets it: the first runs, the version asked is missing.
    std::fs::write(ws.join("go.work"), "go 1.99\n").unwrap();
    assert_eq!(
        detected(&ws),
        ("go1.24.0".into(), "go.work".into(), Some("go1.99".into()))
    );
    std::fs::write(ws.join("go.work"), "go 1.24\ntoolchain go1.27.1\n").unwrap();
    assert_eq!(detected(&ws).2.as_deref(), Some("go1.27.1"));
    // `toolchain default` names none.
    assert_eq!(
        lines_of("go 1.24\ntoolchain default\n"),
        (Some(v("1.24")), None)
    );
}

#[test]
fn gos_settings_are_read_from_its_files() {
    let text =
        "GOPROXY=https://proxy.golang.org,direct\nGOSUMDB=sum.golang.org\n# c\nGOTOOLCHAIN=auto\n";
    assert_eq!(
        value_in(text, "GOPROXY").as_deref(),
        Some("https://proxy.golang.org,direct")
    );
    assert_eq!(value_in(text, "GOPRIVATE"), None);
}

/// The probe against the real `go` (skipped without one on `PATH`): `go
/// version`'s words, which the files said already, and a module asking for
/// a newer Go said missing, nothing fetched (`GOTOOLCHAIN=local`).
#[test]
fn the_real_go_is_probed_and_a_newer_go_line_is_missing() {
    let found = discover(Path::new("."));
    let Some(t) = found
        .toolchains
        .iter()
        .find(|t| t.source == "PATH")
        .cloned()
    else {
        eprintln!("skipped: no go on PATH");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("go.mod"), "module m\n\ngo 1.99\n").unwrap();
    let mut one = Discovery {
        toolchains: vec![Toolchain {
            version: None,
            ..t.clone()
        }],
        ..Discovery::default()
    };
    probe(dir.path(), &mut one);
    let version = one.toolchains[0]
        .version
        .clone()
        .expect("go version answered");
    assert!(version.starts_with("go1."), "{version}");
    assert_eq!(
        Some(&version),
        t.version.as_ref(),
        "the files say what go says"
    );
    assert_eq!(one.missing.as_deref(), Some("go1.99"));
    assert_eq!(one.reason.as_deref(), Some("go.mod"));
    assert_eq!(one.detected.as_deref(), Some(t.key.as_str()));
}
