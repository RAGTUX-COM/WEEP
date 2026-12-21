//! VSTest's TRX file (`--logger trx`), as the .NET 10 SDK's `dotnet test`
//! writes it with xUnit's, NUnit's and MSTest's adapters (seen with
//! Microsoft.NET.Test.Sdk 18.13.0, xunit.runner.visualstudio 4.0.2,
//! NUnit3TestAdapter 6.4.0 and MSTest.TestAdapter 4.5.3):
//!
//! ```text
//! <TestRun ...>
//!   <Results>
//!     <UnitTestResult testId="..." testName="Demo.X.MathTests.Even(a: 2, b: 3)"
//!         duration="00:00:00.0021493" outcome="Failed">
//!       <Output>
//!         <StdOut>hello</StdOut>
//!         <ErrorInfo><Message>...</Message><StackTrace>...</StackTrace></ErrorInfo>
//!       </Output>
//!     </UnitTestResult>
//!   </Results>
//!   <TestDefinitions>
//!     <UnitTest id="...">
//!       <TestMethod codeBase="/w/X/bin/Debug/net10.0/X.dll" className="Demo.X.MathTests" name="Even" />
//!     </UnitTest>
//!   </TestDefinitions>
//! </TestRun>
//! ```
//!
//! A result's `testName` is the adapter's display name: xUnit's is the
//! full name with a theory's arguments, NUnit's the method with a test
//! case's arguments (the full name with `NUnit.DisplayName=FullName`, which
//! the plan passes), MSTest's the method with a data row's (`Even (2,3)`).
//! Its definition gives the class (a nested one after `+`) and the
//! assembly. A skipped test is `NotExecuted`, its reason the message.

use super::super::cc::xml::{tokens, Token};
use super::super::event::Outcome;
use std::collections::HashMap;
use std::time::Duration;

/// One test's result in a TRX file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrxResult {
    /// The test's name in the tree ([`full_name`]).
    pub name: String,
    /// Its class, as its definition names it.
    pub class: String,
    /// Its method's name as the adapter gives it (NUnit's with a case's
    /// arguments).
    pub method: String,
    /// The assembly it ran from (`codeBase`).
    pub assembly: String,
    pub outcome: Option<Outcome>,
    pub duration: Option<Duration>,
    pub stdout: Option<String>,
    pub message: Option<String>,
    pub stack: Option<String>,
}

/// A test's name in the tree: its display name with its class before it
/// where the adapter left the class out (NUnit's and MSTest's), so that
/// every framework's names read `<namespace>.<class>.<method>[(args)]`.
pub fn full_name(class: &str, display: &str) -> String {
    if class.is_empty() || display.starts_with(&format!("{class}.")) {
        display.to_string()
    } else {
        format!("{class}.{display}")
    }
}

/// TRX's outcomes as the tree's: `Passed`; `Failed`, `Error`, `Timeout`
/// and `Aborted` failed; anything else (`NotExecuted`, `Inconclusive`,
/// ...) did not run.
fn outcome(text: &str) -> Outcome {
    match text {
        "Passed" | "PassedButRunAborted" => Outcome::Passed,
        "Failed" | "Error" | "Timeout" | "Aborted" => Outcome::Failed,
        _ => Outcome::Ignored,
    }
}

/// `hh:mm:ss.fffffff`.
pub fn duration(text: &str) -> Option<Duration> {
    let mut parts = text.split(':');
    let hours: f64 = parts.next()?.parse().ok()?;
    let minutes: f64 = parts.next()?.parse().ok()?;
    let seconds: f64 = parts.next()?.parse().ok()?;
    Some(Duration::from_secs_f64(
        hours * 3600.0 + minutes * 60.0 + seconds,
    ))
}

/// The results of a TRX document, in its order.
pub fn read(document: &str) -> Vec<TrxResult> {
    let mut results: Vec<(String, String, TrxResult)> = Vec::new();
    // Each definition's class, method and assembly, by the test's id.
    let mut definitions: HashMap<String, (String, String, String)> = HashMap::new();
    let mut path: Vec<String> = Vec::new();
    // The result open, and the definition open.
    let mut result: Option<(String, String, TrxResult)> = None;
    let mut definition: Option<String> = None;
    for token in tokens(document) {
        match &token {
            Token::Start { name, empty, .. } => {
                match name.as_str() {
                    "UnitTestResult" => {
                        let attr = |k: &str| token.attr(k).unwrap_or("").to_string();
                        let open = TrxResult {
                            outcome: Some(outcome(&attr("outcome"))),
                            duration: token.attr("duration").and_then(duration),
                            ..TrxResult::default()
                        };
                        result = Some((attr("testId"), attr("testName"), open));
                    }
                    "UnitTest" => definition = token.attr("id").map(str::to_string),
                    "TestMethod" => {
                        if let Some(id) = &definition {
                            let attr = |k: &str| token.attr(k).unwrap_or("").to_string();
                            definitions.insert(
                                id.clone(),
                                (attr("className"), attr("name"), attr("codeBase")),
                            );
                        }
                    }
                    _ => {}
                }
                if *empty {
                    if name == "UnitTestResult" {
                        results.extend(result.take());
                    }
                } else {
                    path.push(name.clone());
                }
            }
            Token::End { name } => {
                if name == "UnitTestResult" {
                    results.extend(result.take());
                }
                if path.last() == Some(name) {
                    path.pop();
                }
            }
            Token::Text(text) => {
                let Some((_, _, open)) = &mut result else {
                    continue;
                };
                let field = match path.last().map(String::as_str) {
                    Some("StdOut") => &mut open.stdout,
                    Some("Message") => &mut open.message,
                    Some("StackTrace") => &mut open.stack,
                    _ => continue,
                };
                field.get_or_insert_with(String::new).push_str(text);
            }
        }
    }
    results
        .into_iter()
        .map(|(id, display, mut result)| {
            if let Some((class, method, assembly)) = definitions.get(&id) {
                result.class = class.clone();
                result.method = method.clone();
                result.assembly = assembly.clone();
            }
            result.name = full_name(&result.class, &display);
            result
        })
        .collect()
}
