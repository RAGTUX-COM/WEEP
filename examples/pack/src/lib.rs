//! A sample pack: the action "Count words", a reader of TAP, the Test
//! Anything Protocol, as the test runner `tap`, and what it shows
//! (`weep:pack@0.2.0`): the tool "Words" (the active document's words by
//! how often they come), a status item with the document's word count, and
//! a settings page for both. Its world below names only what it uses.

wit_bindgen::generate!({
    inline: r#"
        package sample:pack;

        world sample {
            import weep:pack/document@0.1.0;
            import weep:pack/notify@0.1.0;
            import weep:pack/settings@0.2.0;
            import weep:pack/shown@0.2.0;
            export weep:pack/actions@0.1.0;
            export weep:pack/test-runner@0.1.0;
            export weep:pack/tool@0.2.0;
            export weep:pack/status@0.2.0;
            export weep:pack/settings-page@0.2.0;
        }
    "#,
    path: "../../crates/weep-plugin/wit",
    world: "sample:pack/sample",
    generate_all,
});

use exports::weep::pack0_1_0::actions::{self, Action, Context};
use exports::weep::pack0_1_0::test_runner::{
    self, Finished, Outcome, Suite, SuiteFinished, SuiteInfo, Summary, TestEvent, Text,
};
use exports::weep::pack0_2_0::{settings_page, status, tool};
use std::cell::RefCell;
use weep::pack0_1_0::types::Stream;
use weep::pack0_1_0::{document, notify::notify};
use weep::pack0_2_0::shown::{self, Surface};
use weep::pack0_2_0::{settings, types::Location};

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
                let words = words(&document::read()?).len();
                notify(&format!("{words} words"));
                // The tool and the status item count again.
                shown::changed(Surface::Tool);
                shown::changed(Surface::Status);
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

/// The pack's settings (`sample.minLength`, `sample.ignoreCase`,
/// `sample.sort`), each as JSON text, or its default.
fn setting(key: &str) -> Option<String> {
    settings::get(key)
}

/// The words of `text` the settings count: at least `minLength` chars,
/// folded to lower case unless `ignoreCase` is off; each with the line
/// (from 1) it first comes on.
fn words(text: &str) -> Vec<(String, u32)> {
    let min: usize = setting("minLength")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let fold = setting("ignoreCase").is_none_or(|v| v == "true");
    let mut out = Vec::new();
    for (ix, line) in text.lines().enumerate() {
        for word in line.split(|c: char| !c.is_alphanumeric()) {
            if word.chars().count() >= min.max(1) {
                let word = if fold { word.to_lowercase() } else { word.to_string() };
                out.push((word, ix as u32 + 1));
            }
        }
    }
    out
}

impl tool::Guest for Sample {
    fn tools() -> Vec<tool::Info> {
        vec![tool::Info {
            id: "words".into(),
            title: "Words".into(),
            icon: tool::Icon::Rows,
        }]
    }

    /// The document's words by how often they come (or by name, with
    /// `sample.sort = "name"`), each opening where it first comes.
    fn model(_id: String, context: Context) -> Result<tool::ToolModel, String> {
        let empty = tool::Empty {
            title: "No words".into(),
            text: "Open a file with some text to see its words here".into(),
            button: Some(tool::Button {
                label: "Count Words".into(),
                action: "word-count".into(),
            }),
        };
        let (Some(path), Ok(text)) = (context.document, document::read()) else {
            return Ok(tool::ToolModel { rows: Vec::new(), empty });
        };
        let mut counted: Vec<(String, u32, u32)> = Vec::new();
        for (word, line) in words(&text) {
            match counted.iter_mut().find(|(w, _, _)| *w == word) {
                Some(entry) => entry.1 += 1,
                None => counted.push((word, 1, line)),
            }
        }
        if setting("sort").as_deref() == Some("\"name\"") {
            counted.sort_by(|a, b| a.0.cmp(&b.0));
        } else {
            counted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        }
        let rows = counted
            .into_iter()
            .take(500)
            .map(|(word, count, line)| tool::Row {
                parent: None,
                key: word.clone(),
                text: word,
                secondary: Some(if count == 1 { "once".into() } else { format!("{count} times") }),
                kind: tool::Kind::Plain,
                location: Some(Location {
                    path: path.clone(),
                    line,
                    column: 1,
                }),
                action: None,
            })
            .collect();
        Ok(tool::ToolModel { rows, empty })
    }
}

impl status::Guest for Sample {
    fn items(context: Context) -> Vec<status::Item> {
        if context.document.is_none() {
            return Vec::new();
        }
        let Ok(text) = document::read() else {
            return Vec::new();
        };
        let n = words(&text).len();
        vec![status::Item {
            key: "words".into(),
            text: if n == 1 { "1 word".into() } else { format!("{n} words") },
            tooltip: Some("Words in this file (Sample)".into()),
            action: Some("word-count".into()),
        }]
    }
}

impl settings_page::Guest for Sample {
    fn schema() -> String {
        r#"{
  "type": "object",
  "properties": {
    "minLength": {
      "type": "integer",
      "title": "Shortest word",
      "description": "Words with fewer letters are not counted",
      "minimum": 1,
      "maximum": 20,
      "default": 1
    },
    "ignoreCase": {
      "type": "boolean",
      "title": "Ignore case",
      "description": "Count Word and word as one",
      "default": true
    },
    "sort": {
      "type": "string",
      "title": "Sort the Words tool",
      "enum": ["count", "name"],
      "default": "count"
    }
  }
}"#
        .into()
    }
}

export!(Sample);
