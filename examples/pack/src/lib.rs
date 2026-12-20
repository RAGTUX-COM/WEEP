//! A sample pack: the action "Count words" and a reader of TAP, the Test
//! Anything Protocol, as the test runner `tap`. It exports these two parts
//! alone: its world below names only what it uses.

wit_bindgen::generate!({
    inline: r#"
        package sample:pack;

        world sample {
            import weep:pack/document@0.1.0;
            import weep:pack/notify@0.1.0;
            export weep:pack/actions@0.1.0;
            export weep:pack/test-runner@0.1.0;
        }
    "#,
    path: "../../crates/weep-plugin/wit",
    world: "sample:pack/sample",
    generate_all,
});

use exports::weep::pack::actions::{self, Action, Context};
use exports::weep::pack::test_runner::{
    self, Finished, Outcome, Suite, SuiteFinished, SuiteInfo, Summary, TestEvent, Text,
};
use std::cell::RefCell;
use weep::pack::types::Stream;
use weep::pack::{document, notify::notify};

struct Sample;

impl actions::Guest for Sample {
    fn list() -> Vec<Action> {
        vec![Action {
            id: "word-count".into(),
            name: "Count words".into(),
            has_check: false,
        }]
    }

    fn check(_id: String, _context: Context) -> bool {
        true
    }

    fn run(id: String, _context: Context) -> Result<(), String> {
        match id.as_str() {
            "word-count" => {
                let words = document::read()?.split_whitespace().count();
                notify(&format!("{words} words"));
                Ok(())
            }
            other => Err(format!("no action {other}")),
        }
    }

    fn resume(_id: String, _process: u32, _context: Context) -> Result<(), String> {
        Ok(())
    }
}

/// One run's TAP: `ok N - name`, `not ok N - name`, a `# SKIP` after the
/// name, the plan `1..N`. The whole run is one suite, `tap`.
struct Tap {
    started: RefCell<bool>,
    summary: RefCell<Summary>,
}

fn summary() -> Summary {
    Summary {
        passed: 0,
        failed: 0,
        ignored: 0,
        measured: 0,
        filtered_out: 0,
        duration_ms: None,
    }
}

impl test_runner::GuestReader for Tap {
    fn new(_dialect: String) -> Self {
        Tap {
            started: RefCell::new(false),
            summary: RefCell::new(summary()),
        }
    }

    fn feed(&self, stream: Stream, line: String) -> Vec<TestEvent> {
        let mut events = Vec::new();
        let (passed, rest) = if let Some(rest) = line.strip_prefix("ok ") {
            (true, rest)
        } else if let Some(rest) = line.strip_prefix("not ok ") {
            (false, rest)
        } else {
            return vec![TestEvent::Text(Text { stream, line })];
        };
        if !self.started.replace(true) {
            events.push(TestEvent::Suite(SuiteInfo {
                suite: 0,
                info: Suite {
                    above: Vec::new(),
                    name: "tap".into(),
                    kind: String::new(),
                    label: "tap".into(),
                    dir: None,
                },
            }));
        }
        // `3 - name # SKIP why`
        let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit()).trim();
        let rest = rest.strip_prefix("- ").unwrap_or(rest);
        let (name, directive) = match rest.split_once(" # ") {
            Some((name, directive)) => (name, Some(directive)),
            None => (rest, None),
        };
        let skip = directive.and_then(|d| d.strip_prefix("SKIP"));
        let mut s = self.summary.borrow_mut();
        let outcome = match (skip, passed) {
            (Some(_), _) => {
                s.ignored += 1;
                Outcome::Ignored
            }
            (None, true) => {
                s.passed += 1;
                Outcome::Passed
            }
            (None, false) => {
                s.failed += 1;
                Outcome::Failed
            }
        };
        events.push(TestEvent::Finished(Finished {
            suite: 0,
            name: name.to_string(),
            outcome,
            duration_ms: None,
            output: None,
            message: skip.map(|why| why.trim().to_string()),
        }));
        events
    }

    fn finish(&self) -> Vec<TestEvent> {
        if !*self.started.borrow() {
            return Vec::new();
        }
        vec![TestEvent::SuiteFinished(SuiteFinished {
            suite: 0,
            summary: *self.summary.borrow(),
            listed: false,
        })]
    }
}

impl test_runner::Guest for Sample {
    type Reader = Tap;

    fn dialects() -> Vec<String> {
        vec!["tap".into()]
    }
}

export!(Sample);
