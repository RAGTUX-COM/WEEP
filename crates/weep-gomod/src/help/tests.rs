use super::*;
use crate::registry::tests::{config, serve_toml, Server};

fn cut(text: &str, r: &Range<usize>) -> String {
    text.chars().skip(r.start).take(r.len()).collect()
}

const TEXT: &str = "module example.com/weep/app

go 1.26

require (
\tgithub.com/BurntSushi/toml v1.3.2
\texample.com/weep/lib v0.0.0
\tmylocal/pkg v1.0.0
\tgit.corp.example/team/x v1.0.0 // indirect
\tgolang.org/x/text v1.2
)

replace example.com/weep/lib => ../lib
";

fn helper(url: &str, cache: &Path, module_cache: Option<PathBuf>) -> GoHelp {
    GoHelp::new(
        Registry::new(config(url, cache)),
        Rules::new(None, Some("*.corp.example"), None),
        module_cache,
    )
}

#[test]
fn the_survey_says_newer_retracted_deprecated_and_what_it_did_not_ask() {
    let server = Server::start();
    serve_toml(&server);
    let cache = tempfile::tempdir().unwrap();
    let help = helper(&server.url, cache.path(), None);
    let sum =
        "github.com/BurntSushi/toml v1.3.2 h1:a=\ngithub.com/BurntSushi/toml v1.3.2/go.mod h1:b=\n";

    // Off, nothing cached: only what the text and go.sum say.
    let off = help.survey(TEXT, Some(sum), Network::Off);
    assert!(off.hints.is_empty());
    let said: Vec<(String, String)> = off
        .findings
        .iter()
        .map(|f| (cut(TEXT, &f.range), f.message.clone()))
        .collect();
    assert_eq!(
        said,
        [
            (
                "v1.0.0".into(),
                "`mylocal/pkg` v1.0.0 is not in go.sum (`go mod tidy` adds it)".into()
            ),
            (
                "v1.0.0".into(),
                "`git.corp.example/team/x` v1.0.0 is not in go.sum (`go mod tidy` adds it)".into()
            ),
            (
                "v1.2".into(),
                "Invalid version \"v1.2\": go.mod names v and three numbers".into()
            ),
        ]
    );
    assert_eq!(off.findings[2].severity, Severity::Error);
    assert_eq!(server.count(), 0);

    // On: the proxy asked for the one path it may be asked about.
    let on = help.survey(TEXT, Some(sum), Network::On);
    let hints: Vec<(String, String)> = on
        .hints
        .iter()
        .map(|h| {
            let line = TEXT.chars().take(h.offset).collect::<String>();
            (
                line.lines().last().unwrap().trim().to_string(),
                h.label.clone(),
            )
        })
        .collect();
    assert_eq!(
        hints,
        [
            (
                "github.com/BurntSushi/toml v1.3.2".into(),
                "latest: v1.5.0".into()
            ),
            (
                "example.com/weep/lib v0.0.0".into(),
                "not looked up: replaced by ../lib".into()
            ),
            (
                "mylocal/pkg v1.0.0".into(),
                "not looked up: no proxy serves it".into()
            ),
            (
                "git.corp.example/team/x v1.0.0".into(),
                "not looked up: private (*.corp.example)".into()
            ),
        ]
    );
    let toml: Vec<&Finding> = on
        .findings
        .iter()
        .filter(|f| f.message.contains("BurntSushi"))
        .collect();
    let messages: Vec<&str> = toml.iter().map(|f| f.message.as_str()).collect();
    assert_eq!(
        messages,
        [
            "`github.com/BurntSushi/toml` is deprecated: use example.com/toml2",
            "A newer version of `github.com/BurntSushi/toml` is available: v1.5.0",
            "v1.3.2 of `github.com/BurntSushi/toml` is retracted: Wrong tag.",
        ]
    );
    assert_eq!(cut(TEXT, &toml[0].range), "github.com/BurntSushi/toml");
    let (title, edit) = toml[1].fix.clone().unwrap();
    assert_eq!(title, "Update version to v1.5.0");
    assert_eq!(
        (cut(TEXT, &edit.range), edit.text.as_str()),
        ("v1.3.2".into(), "v1.5.0")
    );
    assert!(toml[2].fix.is_some());
    // Three requests, for the one module.
    assert_eq!(server.count(), 3);

    // Off again: WEEP's cache answers, nothing is asked.
    let later = help.survey(TEXT, Some(sum), Network::Off);
    assert_eq!(later.hints.len(), 1);
    assert_eq!(server.count(), 3);
}

#[test]
fn a_workspace_beside_replaces_and_its_go_sum_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("app")).unwrap();
    std::fs::write(
        root.join("go.work"),
        "go 1.26\n\nuse ./app\n\nreplace github.com/BurntSushi/toml => ./toml\n",
    )
    .unwrap();
    std::fs::write(root.join("app/go.sum"), "mylocal/pkg v1.0.0 h1:x=\n").unwrap();
    let help = helper("http://127.0.0.1:9", &root.join("cache"), None);
    let s = help.survey_at(&root.join("app/go.mod"), root, TEXT, None, Network::On);
    assert!(s
        .hints
        .iter()
        .any(|h| h.label == "not looked up: replaced by ./toml"));
    // `go.sum` beside the manifest holds `mylocal/pkg`; the toml is replaced.
    let missing: Vec<&str> = s
        .findings
        .iter()
        .filter(|f| f.message.contains("go.sum"))
        .map(|f| f.message.as_str())
        .collect();
    assert_eq!(
        missing,
        ["`git.corp.example/team/x` v1.0.0 is not in go.sum (`go mod tidy` adds it)"]
    );
}

#[test]
fn versions_complete_from_the_proxy_else_the_module_cache() {
    let text = "module m\n\nrequire github.com/BurntSushi/toml v1.\nrequire (\n\tgithub.com/BurntSushi/toml \n)\n";
    let after_dot = text.find("v1.\n").unwrap() + 3;
    let blank = text.find("toml \n").unwrap() + 5;
    let ctx = context(text, after_dot).unwrap();
    assert_eq!(
        (ctx.path.as_str(), ctx.typed.as_str()),
        ("github.com/BurntSushi/toml", "v1.")
    );
    assert_eq!(cut(text, &ctx.replace), "v1.");
    let ctx = context(text, blank).unwrap();
    assert_eq!(
        (ctx.typed.as_str(), ctx.replace.clone()),
        ("", blank..blank)
    );
    // On the path, on `module`, past the version: nothing.
    assert!(context(text, 20).is_none());
    assert!(context(text, 3).is_none());
    assert!(context("require a v1 x", 14).is_none());

    let server = Server::start();
    serve_toml(&server);
    let cache = tempfile::tempdir().unwrap();
    let modcache = tempfile::tempdir().unwrap();
    let list = crate::installed::download_dir(modcache.path(), "github.com/BurntSushi/toml");
    std::fs::create_dir_all(&list).unwrap();
    std::fs::write(list.join("list"), "v1.2.0\nv1.3.0-rc.1\n").unwrap();
    let help = helper(
        &server.url,
        cache.path(),
        Some(modcache.path().to_path_buf()),
    );
    assert!(help.plan(text, after_dot).is_some() && help.plan(text, 3).is_none());
    // Off: the module cache's, releases only.
    let off = help.complete(text, after_dot, Network::Off, false);
    let labels: Vec<(&str, Option<&str>)> = off
        .items
        .iter()
        .map(|i| (i.label.as_str(), i.detail.as_deref()))
        .collect();
    assert_eq!(labels, [("v1.2.0", Some("in the module cache"))]);
    // On: the proxy's, newest first, the retracted one left out.
    let on = help.complete(text, after_dot, Network::On, false);
    let labels: Vec<(&str, Option<&str>)> = on
        .items
        .iter()
        .map(|i| (i.label.as_str(), i.detail.as_deref()))
        .collect();
    assert_eq!(labels, [("v1.5.0", Some("latest")), ("v1.4.0", None)]);
    assert_eq!(on.items[0].replace, after_dot - 3..after_dot);
}
