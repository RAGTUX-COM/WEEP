use super::*;
use serde_json::{json, Value};

pub(crate) const MODULE: &str = r#"// The module.
//
// Deprecated: use example.com/weep/app/v2
module example.com/weep/app // Deprecated: use example.com/weep/app/v2

go 1.25.0

toolchain go1.26.10

godebug (
	default=go1.21
	panicnil=1
)

require golang.org/x/text v0.21.0

require (
	example.com/weep/lib v1.2.3
	"example.com/weep/quoted" v0.1.0
	github.com/BurntSushi/toml v1.4.0 // indirect
	example.com/weep/half
)

replace example.com/weep/lib => ../lib

replace (
	golang.org/x/text v0.21.0 => golang.org/x/text v0.22.0
	example.com/weep/quoted => example.com/fork/quoted v0.1.1
)

exclude golang.org/x/text v0.20.0

retract (
	v1.0.1 // Published by mistake.
	[v1.1.0, v1.1.5]
)

tool golang.org/x/tools/cmd/stringer
"#;

fn texts(words: &[Word]) -> Vec<&str> {
    words.iter().map(|w| w.text.as_str()).collect()
}

#[test]
fn a_go_mod_is_read_with_the_chars_of_its_words() {
    let m = ModFile::parse(MODULE);
    let module = m.module.as_ref().unwrap();
    assert_eq!(module.text, "example.com/weep/app");
    let chars: Vec<char> = MODULE.chars().collect();
    let at = |r: &std::ops::Range<usize>| chars[r.clone()].iter().collect::<String>();
    assert_eq!(at(&module.range), "example.com/weep/app");
    assert_eq!(
        m.deprecated.as_deref(),
        Some("use example.com/weep/app/v2\nDeprecated: use example.com/weep/app/v2")
    );
    assert_eq!(
        deprecation(
            "// Package.\nmodule m // Deprecated: no\n",
            1,
            Some("Deprecated: no")
        ),
        None
    );
    assert_eq!(m.go.as_ref().unwrap().text, "1.25.0");
    assert_eq!(m.toolchain.as_ref().unwrap().text, "go1.26.10");
    assert_eq!(texts(&m.godebug), ["default=go1.21", "panicnil=1"]);
    let reqs: Vec<(&str, Option<&str>, bool)> = m
        .requires
        .iter()
        .map(|r| {
            (
                r.path.text.as_str(),
                r.version.as_ref().map(|v| v.text.as_str()),
                r.indirect,
            )
        })
        .collect();
    assert_eq!(
        reqs,
        [
            ("golang.org/x/text", Some("v0.21.0"), false),
            ("example.com/weep/lib", Some("v1.2.3"), false),
            ("example.com/weep/quoted", Some("v0.1.0"), false),
            ("github.com/BurntSushi/toml", Some("v1.4.0"), true),
            ("example.com/weep/half", None, false),
        ]
    );
    // A quoted path's range holds its quotes; a version's its text.
    assert_eq!(at(&m.requires[2].path.range), "\"example.com/weep/quoted\"");
    assert_eq!(at(&m.requires[1].version.as_ref().unwrap().range), "v1.2.3");
    assert_eq!(m.requires[1].line, 17);
    assert_eq!(m.replaces.len(), 3);
    let lib = m
        .replacement("example.com/weep/lib", Some("v1.2.3"))
        .unwrap();
    assert!(lib.is_folder() && lib.new.path.text == "../lib");
    let text = m.replacement("golang.org/x/text", Some("v0.21.0")).unwrap();
    assert_eq!(text.new.version.as_ref().unwrap().text, "v0.22.0");
    assert!(m
        .replacement("golang.org/x/text", Some("v0.19.0"))
        .is_none());
    assert!(m.excluded("golang.org/x/text", "v0.20.0"));
    assert!(!m.excluded("golang.org/x/text", "v0.21.0"));
    let retracts: Vec<(&str, &str, Option<&str>)> = m
        .retracts
        .iter()
        .map(|r| (r.low.as_str(), r.high.as_str(), r.rationale.as_deref()))
        .collect();
    assert_eq!(
        retracts,
        [
            ("v1.0.1", "v1.0.1", Some("Published by mistake.")),
            ("v1.1.0", "v1.1.5", None)
        ]
    );
    assert_eq!(texts(&m.tools), ["golang.org/x/tools/cmd/stringer"]);
}

#[test]
fn half_typed_text_is_read_as_far_as_it_goes() {
    let m = ModFile::parse("module m\nrequire (\n\texample.com/a v1\n\t\"open\n");
    assert_eq!(m.requires.len(), 2);
    assert_eq!(m.requires[1].path.text, "open");
    let w = ModFile::parse("go 1.26\n\nuse (\n\t./app\n\t./svc // the service\n)\nuse ./tools\n");
    assert_eq!(texts(&w.uses), ["./app", "./svc", "./tools"]);
    assert!(ModFile::parse("").module.is_none());
}

/// The same files read by the real `go` (`go mod edit -json`, `go work
/// edit -json`, which read the file alone and fetch nothing), skipped
/// without one on `PATH`: every directive agrees.
#[test]
fn the_go_commands_own_reading_agrees() {
    if weep_toolchain::find_on("go", std::env::var_os("PATH").as_deref()).is_none() {
        eprintln!("skipped: no go on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("go.mod"), MODULE).unwrap();
    // `go mod edit` refuses a requirement without a version; a work file.
    let module = MODULE.replace("\texample.com/weep/half\n", "");
    std::fs::write(dir.path().join("go.mod"), &module).unwrap();
    std::fs::write(
        dir.path().join("go.work"),
        "go 1.26\n\ntoolchain go1.26.10\n\nuse (\n\t.\n\t./svc // the service\n)\n\nreplace example.com/x v1.0.0 => ./x\n",
    )
    .unwrap();
    let run = |args: &[&str]| -> Value {
        let out = std::process::Command::new("go")
            .args(args)
            .current_dir(dir.path())
            .env("GOTOOLCHAIN", "local")
            .env("GOPROXY", "off")
            .env("GOENV", "off")
            .env("GOFLAGS", "")
            .env("HOME", dir.path())
            .env("GOPATH", dir.path().join("gopath"))
            .env("GOCACHE", dir.path().join("cache"))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    };
    let go = run(&["mod", "edit", "-json"]);
    let m = ModFile::parse(&module);
    assert_eq!(go["Module"]["Path"], json!(m.module.as_ref().unwrap().text));
    assert_eq!(
        go["Module"]["Deprecated"],
        json!(m.deprecated.as_deref().unwrap())
    );
    assert_eq!(go["Go"], json!(m.go.as_ref().unwrap().text));
    assert_eq!(go["Toolchain"], json!(m.toolchain.as_ref().unwrap().text));
    let requires: Vec<Value> = m
        .requires
        .iter()
        .map(|r| {
            let mut v = json!({"Path": r.path.text, "Version": r.version.as_ref().unwrap().text});
            if r.indirect {
                v["Indirect"] = json!(true);
            }
            v
        })
        .collect();
    assert_eq!(go["Require"], json!(requires));
    let replaces: Vec<Value> = m
        .replaces
        .iter()
        .map(|r| {
            let side = |v: &Version| {
                let mut o = json!({"Path": v.path.text});
                if let Some(version) = &v.version {
                    o["Version"] = json!(version.text);
                }
                o
            };
            json!({"Old": side(&r.old), "New": side(&r.new)})
        })
        .collect();
    assert_eq!(go["Replace"], json!(replaces));
    assert_eq!(
        go["Exclude"],
        json!([{"Path": "golang.org/x/text", "Version": "v0.20.0"}])
    );
    let retracts: Vec<Value> = m
        .retracts
        .iter()
        .map(|r| {
            let mut v = json!({"Low": r.low, "High": r.high});
            if let Some(why) = &r.rationale {
                v["Rationale"] = json!(why);
            }
            v
        })
        .collect();
    assert_eq!(go["Retract"], json!(retracts));
    assert_eq!(go["Tool"], json!([{"Path": m.tools[0].text}]));
    // `godebug` is not in Go 1.26's JSON; its words are checked above.

    let work = run(&["work", "edit", "-json"]);
    let w = ModFile::parse(&std::fs::read_to_string(dir.path().join("go.work")).unwrap());
    assert_eq!(work["Go"], json!(w.go.as_ref().unwrap().text));
    // Go 1.26's `go work edit -json` leaves the `toolchain` line out.
    assert_eq!(w.toolchain.as_ref().unwrap().text, "go1.26.10");
    let uses: Vec<&str> = work["Use"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["DiskPath"].as_str().unwrap())
        .collect();
    assert_eq!(uses, texts(&w.uses));
    assert_eq!(
        work["Replace"][0]["New"]["Path"],
        json!(w.replaces[0].new.path.text)
    );
}
