//! The guest of `tests/host.rs`: actions that behave, one for each thing a
//! pack should not do, every import, a test runner dialect, a build tool
//! and manifest help; and of `weep:pack@0.2.0` a tool, status items, a
//! settings page, code vision and a Goto group, with its two imports.

wit_bindgen::generate!({
    world: "pack",
    path: "../../wit",
    generate_all,
});

use exports::weep::pack0_1_0::actions::{self, Action, Context};
use exports::weep::pack0_1_0::build_tool::{self, Node};
use exports::weep::pack0_1_0::manifest_help::{
    self, Completion, Finding, Fix, Hint, Item, Severity, SurveyResult,
};
use exports::weep::pack0_1_0::test_runner::{
    self, Assertion, Comparison, Failed, Failure, Finished, Location, Outcome, Output, Suite,
    SuiteFinished, SuiteInfo, SuiteStarted, Summary, Test, TestEvent, Text,
};
use exports::weep::pack0_2_0::{code_vision, goto, settings_page, status, tool};
use std::cell::RefCell;
use weep::pack0_1_0::types::{Edit, Range, Stream};
use weep::pack0_1_0::{data, document, notify::notify, processes, workspace};
use weep::pack0_2_0::shown::{self, Surface};
use weep::pack0_2_0::{settings, types::Location as Place};

struct TestGuest;

fn action(id: &str, name: &str, has_check: bool) -> Action {
    Action {
        id: id.into(),
        name: name.into(),
        has_check,
    }
}

#[allow(clippy::empty_loop)]
fn spin() -> ! {
    loop {}
}

thread_local! {
    /// Runs of `memo` since the instance started.
    static MEMO: RefCell<u32> = const { RefCell::new(0) };
    /// Runs of `refresh` since the instance started.
    static REFRESHES: RefCell<u32> = const { RefCell::new(0) };
    /// Lines of each process so far.
    static LINES: RefCell<Vec<(u32, String)>> = const { RefCell::new(Vec::new()) };
}

fn start(program: &str, args: &[&str]) -> Result<(), String> {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let id = processes::start(program, &args, None)?;
    notify(&format!("started {id}"));
    Ok(())
}

impl actions::Guest for TestGuest {
    fn list() -> Vec<Action> {
        vec![
            action("count", "Count words", true),
            action("upper", "Upper case", false),
            action("read-file", "Read src/a.txt", false),
            action("read-outside", "Read ../secret", false),
            action("list-root", "List the root", false),
            action("write-file", "Write src/a.txt", false),
            action("write-then-fail", "Write src/a.txt, then fail", false),
            action("data", "Count runs in data", false),
            action("memo", "Count runs in memory", false),
            action("spin", "Never return", false),
            action("crash", "Trap", false),
            action("slow-check", "Never answer its check", true),
            action("start-in-check", "Start a process from a check", true),
            action("echo", "Echo", false),
            action("sleep", "Sleep", false),
            action("group", "A shell with a child", false),
            action("undeclared", "Start cat", false),
            action("refresh", "Fill the tool", false),
            action("chosen", "Say what was chosen", false),
            action("setting", "Say the greeting", false),
            action("say-changed", "Say a change from a check", true),
        ]
    }

    fn check(id: String, context: Context) -> bool {
        match id.as_str() {
            "count" => context.document.is_some_and(|p| p.ends_with(".txt")),
            "slow-check" => spin(),
            // True only if the check was refused the process.
            "start-in-check" => processes::start("echo", &[], None).is_err(),
            // Heard nowhere: only an action's run or resume may say so.
            "say-changed" => {
                shown::changed(Surface::Tool);
                true
            }
            _ => false,
        }
    }

    fn run(id: String, _context: Context) -> Result<(), String> {
        match id.as_str() {
            "count" => {
                let words = document::read()?.split_whitespace().count();
                notify(&format!("{words} words"));
                Ok(())
            }
            "upper" => {
                let text = document::read()?;
                let first = text.split_whitespace().next().unwrap_or("").to_string();
                document::edit(&[Edit {
                    range: Range {
                        start: 0,
                        end: first.chars().count() as u32,
                    },
                    text: first.to_uppercase(),
                }])
            }
            "read-file" => {
                notify(&workspace::read("src/a.txt")?);
                Ok(())
            }
            "read-outside" => match workspace::read("../secret") {
                Ok(text) => Err(format!("read {text}")),
                Err(e) => {
                    notify(&format!("refused: {e}"));
                    Ok(())
                }
            },
            "list-root" => {
                let roots = workspace::roots()?;
                let entries = workspace::list(&roots[0])?;
                let names: Vec<String> = entries
                    .iter()
                    .map(|e| format!("{}{}", e.name, if e.is_dir { "/" } else { "" }))
                    .collect();
                notify(&names.join(" "));
                Ok(())
            }
            "write-file" => {
                let text = workspace::read("src/a.txt")?;
                workspace::write("src/a.txt", &format!("{text}more\n"))?;
                // What it wrote is what it reads back before the write is made.
                notify(&workspace::read("src/a.txt")?);
                Ok(())
            }
            "write-then-fail" => {
                workspace::write("src/a.txt", "lost\n")?;
                Err("failed after the write".into())
            }
            "data" => {
                let runs: u32 = data::read("runs.txt")?
                    .and_then(|t| t.trim().parse().ok())
                    .unwrap_or(0);
                data::write("runs.txt", &format!("{}\n", runs + 1))?;
                notify(&format!("runs: {}", runs + 1));
                Ok(())
            }
            "memo" => {
                let n = MEMO.with(|m| {
                    *m.borrow_mut() += 1;
                    *m.borrow()
                });
                notify(&format!("memo {n}"));
                Ok(())
            }
            "spin" => spin(),
            "crash" => unreachable!("the test guest's trap"),
            "echo" => start("echo", &["hello", "world"]),
            "sleep" => start("sleep", &["30"]),
            "group" => start("sh", &["-c", "sleep 30 & echo $!; wait"]),
            "undeclared" => match processes::start("cat", &[], None) {
                Ok(_) => Err("cat started".into()),
                Err(e) => {
                    notify(&format!("refused: {e}"));
                    Ok(())
                }
            },
            "refresh" => {
                REFRESHES.with(|r| *r.borrow_mut() += 1);
                shown::changed(Surface::Tool);
                shown::changed(Surface::Status);
                Ok(())
            }
            "chosen" => {
                notify(&format!(
                    "chosen {}",
                    shown::chosen().unwrap_or("nothing".into())
                ));
                Ok(())
            }
            "setting" => {
                notify(&format!(
                    "greeting {} loud {} tags {} limits {} other {}",
                    settings::get("greeting").unwrap_or("none".into()),
                    settings::get("loud").unwrap_or("none".into()),
                    settings::get("tags").unwrap_or("none".into()),
                    settings::get("limits").unwrap_or("none".into()),
                    settings::get("other.key").unwrap_or("none".into()),
                ));
                Ok(())
            }
            "say-changed" => Ok(()),
            other => Err(format!("unknown action {other}")),
        }
    }

    fn resume(id: String, process: u32, _context: Context) -> Result<(), String> {
        let news = processes::poll(process)?;
        LINES.with(|l| {
            let mut l = l.borrow_mut();
            for line in news.lines {
                l.push((process, line.text.clone()));
                if id == "group" {
                    notify(&format!("child {}", line.text));
                }
            }
        });
        if let Some(exit) = news.exit {
            let said: Vec<String> = LINES.with(|l| {
                l.borrow()
                    .iter()
                    .filter(|(p, _)| *p == process)
                    .map(|(_, t)| t.clone())
                    .collect()
            });
            let exit = match exit {
                processes::Exit::Code(c) => format!("code {c}"),
                processes::Exit::Signal(s) => format!("signal {s}"),
                processes::Exit::TimedOut => "timed out".to_string(),
                processes::Exit::Stopped => "stopped".to_string(),
            };
            notify(&format!("{id} said: {}; {exit}", said.join(" ")));
        }
        Ok(())
    }
}

/// weep-run's test line protocol (`testing/lines.rs`), a line each, fields
/// parted by tabs: `suite <file> <count>`, `start <name>`,
/// `out <name> <text>`, `ok|fail <name> <ms>`, `skip <name> <why>`,
/// `end <ms>`, `garbled`. A `fail`'s `expected:` and `actual:` output lines
/// become its comparison, `at <path>:<line>` its place.
struct LinesReader {
    state: RefCell<State>,
}

struct State {
    suite: Option<u32>,
    suites: u32,
    summary: Summary,
    output: Vec<(String, String)>,
}

fn empty() -> Summary {
    Summary {
        passed: 0,
        failed: 0,
        ignored: 0,
        measured: 0,
        filtered_out: 0,
        duration_ms: None,
    }
}

fn field<'a>(output: &'a [(String, String)], name: &str, key: &str) -> Option<&'a str> {
    output
        .iter()
        .filter(|(n, _)| n == name)
        .find_map(|(_, t)| t.strip_prefix(key))
        .map(str::trim)
}

impl test_runner::GuestReader for LinesReader {
    fn new(dialect: String) -> Self {
        if dialect == "spin-reader" {
            spin();
        }
        LinesReader {
            state: RefCell::new(State {
                suite: None,
                suites: 0,
                summary: empty(),
                output: Vec::new(),
            }),
        }
    }

    fn feed(&self, stream: Stream, line: String) -> Vec<TestEvent> {
        let mut s = self.state.borrow_mut();
        let parts: Vec<&str> = line.split('\t').collect();
        let suite = s.suite.unwrap_or(0);
        let test = |name: &str| Test {
            suite,
            name: name.to_string(),
        };
        match parts.as_slice() {
            ["suite", file, count] => {
                let ix = s.suites;
                s.suites += 1;
                s.suite = Some(ix);
                s.summary = empty();
                vec![
                    TestEvent::Suite(SuiteInfo {
                        suite: ix,
                        info: Suite {
                            above: Vec::new(),
                            name: file.to_string(),
                            kind: String::new(),
                            label: file.to_string(),
                            dir: None,
                        },
                    }),
                    TestEvent::SuiteStarted(SuiteStarted {
                        suite: ix,
                        test_count: count.parse().unwrap_or(0),
                    }),
                ]
            }
            ["start", name] => vec![TestEvent::Started(test(name))],
            ["out", name, text] => {
                s.output.push((name.to_string(), text.to_string()));
                vec![TestEvent::Output(Output {
                    suite,
                    name: name.to_string(),
                    text: format!("{text}\n"),
                })]
            }
            [verdict @ ("ok" | "fail"), name, ms] => {
                let passed = *verdict == "ok";
                if passed {
                    s.summary.passed += 1;
                } else {
                    s.summary.failed += 1;
                }
                let mut events = vec![TestEvent::Finished(Finished {
                    suite,
                    name: name.to_string(),
                    outcome: if passed {
                        Outcome::Passed
                    } else {
                        Outcome::Failed
                    },
                    duration_ms: ms.parse().ok(),
                    output: None,
                    message: None,
                })];
                if !passed {
                    let comparison = match (
                        field(&s.output, name, "expected:"),
                        field(&s.output, name, "actual:"),
                    ) {
                        (Some(left), Some(right)) => Some(Comparison {
                            kind: Assertion::Eq,
                            left: left.into(),
                            right: right.into(),
                            message: None,
                        }),
                        _ => None,
                    };
                    let location = field(&s.output, name, "at ").and_then(|place| {
                        let (path, line) = place.rsplit_once(':')?;
                        Some(Location {
                            path: path.into(),
                            line: line.parse().ok()?,
                            column: 1,
                        })
                    });
                    events.push(TestEvent::Failure(Failed {
                        suite,
                        name: name.to_string(),
                        failure: Failure {
                            location,
                            message: "values differ".into(),
                            comparison,
                        },
                    }));
                }
                events
            }
            ["skip", name, why] => {
                s.summary.ignored += 1;
                vec![TestEvent::Finished(Finished {
                    suite,
                    name: name.to_string(),
                    outcome: Outcome::Ignored,
                    duration_ms: None,
                    output: None,
                    message: Some(why.to_string()),
                })]
            }
            ["end", ms] => {
                s.suite = None;
                let mut summary = s.summary;
                summary.duration_ms = ms.parse().ok();
                vec![TestEvent::SuiteFinished(SuiteFinished {
                    suite,
                    summary,
                    listed: false,
                })]
            }
            ["garbled"] => vec![TestEvent::Unreadable],
            ["spin"] => spin(),
            _ => vec![TestEvent::Text(Text { stream, line })],
        }
    }

    fn finish(&self) -> Vec<TestEvent> {
        let s = self.state.borrow();
        match s.suite {
            // A file that never ended counts as failed.
            Some(suite) => vec![TestEvent::BuildFinished(false), {
                TestEvent::SuiteFinished(SuiteFinished {
                    suite,
                    summary: s.summary,
                    listed: false,
                })
            }],
            None => Vec::new(),
        }
    }
}

impl test_runner::Guest for TestGuest {
    type Reader = LinesReader;

    fn dialects() -> Vec<String> {
        vec!["lines".into(), "spin-reader".into()]
    }
}

impl build_tool::Guest for TestGuest {
    /// Each line a path of `/`-parted names: a row for each, nested.
    fn project(manifest: String, text: String) -> Result<Vec<Node>, String> {
        if text.trim().is_empty() {
            return Err(format!("{manifest} names nothing"));
        }
        let mut rows: Vec<Node> = Vec::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let mut parent: Option<u32> = None;
            let mut path = String::new();
            for part in line.split('/') {
                if !path.is_empty() {
                    path.push('/');
                }
                path.push_str(part);
                parent = Some(match rows.iter().position(|r| r.id == path) {
                    Some(ix) => ix as u32,
                    None => {
                        rows.push(Node {
                            parent,
                            id: path.clone(),
                            label: part.to_string(),
                            note: String::new(),
                            icon: Some(build_tool::Icon::Script),
                            tip: None,
                            file: Some(manifest.clone()),
                            actions: vec![build_tool::Action {
                                id: "run".into(),
                                kind: build_tool::ActionKind::Run,
                                label: format!("Run '{part}'"),
                            }],
                            check: None,
                        });
                        (rows.len() - 1) as u32
                    }
                });
            }
        }
        Ok(rows)
    }

    fn launch(_manifest: String, node: String, action: String) -> Option<String> {
        (action == "run").then(|| {
            format!(r#"{{"name":"{node}","type":"command","program":"echo","args":["{node}"]}}"#)
        })
    }
}

impl manifest_help::Guest for TestGuest {
    /// A hint after each `key = value` line; a finding on a line that is
    /// not one, with a fix that adds `= ""`.
    fn survey(_manifest: String, text: String) -> SurveyResult {
        let mut out = SurveyResult {
            hints: Vec::new(),
            findings: Vec::new(),
        };
        let mut offset = 0u32;
        for line in text.split_inclusive('\n') {
            let body = line.trim_end_matches('\n');
            let len = body.chars().count() as u32;
            if body.contains('=') {
                out.hints.push(Hint {
                    offset: offset + len,
                    label: "ok".into(),
                });
            } else if !body.trim().is_empty() {
                out.findings.push(Finding {
                    range: Range {
                        start: offset,
                        end: offset + len,
                    },
                    message: "not a key".into(),
                    severity: Severity::Warning,
                    fix: Some(Fix {
                        title: "Add a value".into(),
                        edit: Edit {
                            range: Range {
                                start: offset + len,
                                end: offset + len,
                            },
                            text: " = \"\"".into(),
                        },
                    }),
                });
            }
            offset += line.chars().count() as u32;
        }
        out
    }

    /// `alpha`, `beta` and `gamma`, those the word before the caret starts.
    fn complete(_manifest: String, text: String, offset: u32) -> Completion {
        let before: String = text.chars().take(offset as usize).collect();
        let typed: String = before
            .chars()
            .rev()
            .take_while(|c| c.is_alphanumeric())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let start = offset - typed.chars().count() as u32;
        let items = ["alpha", "beta", "gamma"]
            .into_iter()
            .filter(|w| w.starts_with(&typed))
            .map(|w| Item {
                label: w.into(),
                insert: format!("{w} = \"$0\""),
                detail: Some("a key".into()),
                replace: Range { start, end: offset },
            })
            .collect();
        Completion { typed, items }
    }
}

fn row(parent: Option<u32>, key: &str, kind: tool::Kind) -> tool::Row {
    tool::Row {
        parent,
        key: key.into(),
        text: key.into(),
        secondary: None,
        kind,
        location: None,
        action: None,
    }
}

impl tool::Guest for TestGuest {
    fn tools() -> Vec<tool::Info> {
        vec![
            tool::Info {
                id: "items".into(),
                title: "Items".into(),
                icon: tool::Icon::Rows,
            },
            tool::Info {
                id: "slow".into(),
                title: "Never answers".into(),
                icon: tool::Icon::Tree,
            },
        ]
    }

    fn model(id: String, _context: Context) -> Result<tool::ToolModel, String> {
        if id == "slow" {
            spin();
        }
        let empty = tool::Empty {
            title: "No items".into(),
            text: "Fill the tool to see some".into(),
            button: Some(tool::Button {
                label: "Fill".into(),
                action: "refresh".into(),
            }),
        };
        let refreshes = REFRESHES.with(|r| *r.borrow());
        // Fill, always; the chosen row's key said, once there are rows.
        let buttons = vec![
            tool::ToolbarButton {
                icon: tool::ButtonIcon::Refresh,
                tooltip: "Fill".into(),
                action: "refresh".into(),
                enabled: true,
            },
            tool::ToolbarButton {
                icon: tool::ButtonIcon::Run,
                tooltip: "Say the chosen row".into(),
                action: "chosen".into(),
                enabled: refreshes > 0,
            },
        ];
        if refreshes == 0 {
            return Ok(tool::ToolModel {
                rows: Vec::new(),
                empty,
                buttons,
            });
        }
        let mut a = row(None, "a", tool::Kind::Folder);
        a.secondary = Some(format!("{refreshes} fills"));
        let mut file = row(Some(0), "a/file", tool::Kind::File);
        file.location = Some(Place {
            path: "src/a.txt".into(),
            line: 1,
            column: 1,
        });
        let mut run = row(Some(0), "a/run", tool::Kind::Passed);
        run.action = Some("chosen".into());
        Ok(tool::ToolModel {
            rows: vec![a, file, run, row(None, "b", tool::Kind::Error)],
            empty,
            buttons,
        })
    }
}

impl status::Guest for TestGuest {
    fn items(context: Context) -> Vec<status::Item> {
        let name = context
            .document
            .as_deref()
            .and_then(|p| p.rsplit('/').next())
            .unwrap_or("no document")
            .to_string();
        let fills = REFRESHES.with(|r| *r.borrow());
        vec![status::Item {
            key: "doc".into(),
            text: format!("{name} ({fills})"),
            tooltip: Some("The document".into()),
            action: Some("chosen".into()),
        }]
    }
}

impl settings_page::Guest for TestGuest {
    fn schema() -> String {
        r#"{"type": "object", "properties": {
            "greeting": {"type": "string", "title": "Greeting", "description": "What to say", "default": "hello"},
            "loud": {"type": "boolean", "title": "Loud", "default": false},
            "tags": {"type": "array", "title": "Tags", "items": {"type": "string"}, "default": ["a"]},
            "limits": {"type": "object", "title": "Limits", "properties": {
                "lines": {"type": "integer", "minimum": 0}, "strict": {"type": "boolean"}
            }, "default": {"lines": 3}}
        }}"#
        .into()
    }
}

impl code_vision::Guest for TestGuest {
    /// An entry over each line that starts with `#`.
    fn entries(_context: Context) -> Vec<code_vision::Entry> {
        let Ok(text) = document::read() else {
            return Vec::new();
        };
        text.lines()
            .enumerate()
            .filter(|(_, l)| l.starts_with('#'))
            .map(|(ix, l)| code_vision::Entry {
                key: format!("line {}", ix + 1),
                line: ix as u32 + 1,
                label: format!("{} chars", l.chars().count()),
                action: Some("chosen".into()),
            })
            .collect()
    }

    /// A mark on each line that starts with `#`: a heading of the first
    /// level is implemented, a deeper one implementing.
    fn marks(_context: Context) -> Vec<code_vision::Mark> {
        let Ok(text) = document::read() else {
            return Vec::new();
        };
        text.lines()
            .enumerate()
            .filter(|(_, l)| l.starts_with('#'))
            .map(|(ix, l)| {
                let level = l.chars().take_while(|c| *c == '#').count();
                code_vision::Mark {
                    key: format!("mark {}", ix + 1),
                    line: ix as u32 + 1,
                    kind: if level == 1 {
                        code_vision::MarkKind::Implemented
                    } else {
                        code_vision::MarkKind::Implementing
                    },
                    tooltip: format!("Heading of level {level}"),
                    action: Some("chosen".into()),
                }
            })
            .collect()
    }
}

impl goto::Guest for TestGuest {
    fn group(_context: Context) -> goto::ItemGroup {
        goto::ItemGroup {
            title: "Test items".into(),
            before_query: true,
            items: vec![
                goto::Item {
                    key: "file".into(),
                    text: "alpha file".into(),
                    secondary: Some("src".into()),
                    location: Some(Place {
                        path: "src/a.txt".into(),
                        line: 1,
                        column: 1,
                    }),
                    action: None,
                },
                goto::Item {
                    key: "run".into(),
                    text: "alpha action".into(),
                    secondary: None,
                    location: None,
                    action: Some("chosen".into()),
                },
            ],
        }
    }
}

export!(TestGuest);
