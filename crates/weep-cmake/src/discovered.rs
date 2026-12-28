//! CTest's tests matched to the GoogleTest tests they run.
//! `gtest_discover_tests` declares a test for each of a program's, with a
//! name of its own making: a prefix, a parameterised test by its value
//! (`d.Nums/P.Even/3`), a typed one by its type (`Ty.Zero<long>`). Its
//! command still names the program's own (`--gtest_filter=Nums/P.Even/1`),
//! and the program's listing says where that one stands in the source,
//! where CTest knows only the generated file that declared it.
//!
//! [`list`] is the launcher's `ctest-list`: `ctest --show-only=json-v1`
//! with a `weep` member (`name`, `file`, `line`) in each test so matched.
//! It runs the listed programs' own listings, as the Tests tool's listing
//! of a program does, after a run of them the user started.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long one program may take to list its tests (an estimate).
const LIMIT: Duration = Duration::from_secs(10);

/// GoogleTest's own name in a test's command: a `--gtest_filter` of one
/// test, no pattern.
pub fn own_name(command: &[&str]) -> Option<String> {
    let filter = command
        .iter()
        .find_map(|a| a.strip_prefix("--gtest_filter="))?;
    let one = filter.contains('.') && !filter.contains(['*', '?', ':', '-']);
    one.then(|| filter.to_string())
}

/// A program's tests by name, with their places: GoogleTest's JSON listing.
pub fn places(listing: &Value) -> HashMap<String, (String, u64)> {
    let of = |v: &Value, key: &str| {
        v.get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let mut out = HashMap::new();
    for suite in of(listing, "testsuites") {
        for test in of(&suite, "testsuite") {
            let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(String::from);
            let named = text(&suite, "name").zip(text(&test, "name"));
            let place = text(&test, "file").zip(test.get("line").and_then(Value::as_u64));
            if let (Some((suite, name)), Some(place)) = (named, place) {
                out.insert(format!("{suite}.{name}"), place);
            }
        }
    }
    out
}

/// Gives a program's JSON listing, run in a folder with an environment.
pub type Ask<'a> = dyn Fn(&str, Option<&str>, &[(String, String)]) -> Option<Value> + 'a;

/// Matches `listing`'s tests (CTest's JSON) to their programs' own:
/// `ask` is asked once a program.
pub fn matched(listing: &mut Value, ask: &Ask<'_>) {
    let mut programs: HashMap<String, HashMap<String, (String, u64)>> = HashMap::new();
    let tests = listing.get_mut("tests").and_then(Value::as_array_mut);
    for test in tests.into_iter().flatten() {
        let property = |key: &str| {
            test.get("properties")?
                .as_array()?
                .iter()
                .find(|p| p.get("name").and_then(Value::as_str) == Some(key))?
                .get("value")
        };
        let command: Vec<&str> = test
            .get("command")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let Some((program, name)) = command.first().copied().zip(own_name(&command)) else {
            continue;
        };
        let places = programs.entry(program.to_string()).or_insert_with(|| {
            let environment: Vec<(String, String)> = property("ENVIRONMENT")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str()?.split_once('='))
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            let dir = property("WORKING_DIRECTORY").and_then(Value::as_str);
            ask(program, dir, &environment)
                .map(|v| places(&v))
                .unwrap_or_default()
        });
        let mut own = json!({ "name": name });
        if let Some((file, line)) = places.get(&name) {
            own["file"] = json!(file);
            own["line"] = json!(line);
        }
        if let Some(test) = test.as_object_mut() {
            test.insert("weep".into(), own);
        }
    }
}

/// A GoogleTest program's own listing; `None` when it gives none in time.
fn ask(program: &str, dir: Option<&str>, environment: &[(String, String)]) -> Option<Value> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let report = std::env::temp_dir().join(format!(
        "weep-gtest-places-{}-{}.json",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut command = Command::new(program);
    command
        .arg("--gtest_list_tests")
        .arg(format!("--gtest_output=json:{}", report.display()))
        .envs(environment.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = dir.filter(|d| Path::new(d).is_dir()) {
        command.current_dir(dir);
    }
    crate::launcher::no_window(&mut command);
    let mut child = command.spawn().ok()?;
    let started = Instant::now();
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if started.elapsed() < LIMIT => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let text = std::fs::read(&report).ok();
    let _ = std::fs::remove_file(&report);
    serde_json::from_slice(&text.filter(|_| ended)?).ok()
}

/// `ctest`'s listing with `args`, each GoogleTest test matched to its
/// program's own; what CTest printed when that is no listing.
pub fn list(ctest: &Path, args: &[String]) -> Result<String, String> {
    let mut command = Command::new(ctest);
    command.args(args).stdin(Stdio::null());
    crate::launcher::no_window(&mut command);
    let out = command
        .output()
        .map_err(|e| format!("{}: {e}", ctest.display()))?;
    let Ok(mut listing) = serde_json::from_slice::<Value>(&out.stdout) else {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    };
    matched(&mut listing, &ask);
    Ok(listing.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_discovered_test_is_matched_to_the_programs_own() {
        assert_eq!(
            own_name(&["/b/gt", "--gtest_filter=Nums/P.Even/1", "--x"]).as_deref(),
            Some("Nums/P.Even/1")
        );
        for filter in ["Math.*", "A.b:A.c", "A.b-A.c", "all"] {
            let flag = format!("--gtest_filter={filter}");
            assert_eq!(own_name(&["/b/gt", &flag]), None, "{filter}");
        }
        assert_eq!(own_name(&["/b/gt"]), None);

        let mut listing = json!({"tests": [
            {"name": "d.Nums/P.Even/3",
             "command": ["/b/gt", "--gtest_filter=Nums/P.Even/1"],
             "properties": [{"name": "WORKING_DIRECTORY", "value": "/b"},
                            {"name": "ENVIRONMENT", "value": ["A=1"]}]},
            {"name": "d.New.One", "command": ["/b/gt", "--gtest_filter=New.One"]},
            {"name": "whole", "command": ["/b/gt"]},
            {"name": "not built"}]});
        let asked = std::cell::RefCell::new(Vec::new());
        matched(&mut listing, &|program, dir, env| {
            asked
                .borrow_mut()
                .push((program.to_string(), dir.map(String::from), env.to_vec()));
            Some(json!({"testsuites": [{"name": "Nums/P", "testsuite": [
                {"name": "Even/0", "file": "/w/t.cpp", "line": 14},
                {"name": "Even/1", "file": "/w/t.cpp", "line": 15}]}]}))
        });
        assert_eq!(
            *asked.borrow(),
            [(
                "/b/gt".to_string(),
                Some("/b".to_string()),
                vec![("A".to_string(), "1".to_string())]
            )],
            "once a program"
        );
        let tests = &listing["tests"];
        assert_eq!(
            tests[0]["weep"],
            json!({"name": "Nums/P.Even/1", "file": "/w/t.cpp", "line": 15})
        );
        assert_eq!(tests[1]["weep"], json!({"name": "New.One"}));
        assert!(tests[2].get("weep").is_none() && tests[3].get("weep").is_none());
    }
}
