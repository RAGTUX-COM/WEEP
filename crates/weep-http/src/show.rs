//! A response as the text a tab shows: the status line, the headers, the
//! body (JSON laid out, a binary body by its size), then the time and the
//! size. The words are WEEP's own.

use crate::send::{Body, Response};
use std::time::Duration;

/// The most text JSON is laid out to; a body that would be longer so is
/// shown as it was received.
const MAX_LAID: usize = 8 * 1024 * 1024;

/// The most lines of a body shown: a run tab holds a row for each. Laid
/// out JSON of more is shown as it was received, any other body cut.
const MAX_LINES: usize = 200_000;

/// Whether `text` is JSON.
pub fn is_json(text: &str) -> bool {
    serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok()
}

/// JSON text laid out two spaces a level, if it is JSON and no more than
/// `limit` bytes and `lines` lines so (deep nesting makes the blanks many
/// times the text).
/// Keys keep their order and numbers their digits: only the blanks
/// between tokens change.
fn pretty_json(text: &str, limit: usize, lines: usize) -> Option<String> {
    if !is_json(text) {
        return None;
    }
    let mut breaks = 0;
    let mut out = String::with_capacity(text.len().min(limit));
    let mut depth = 0usize;
    let mut chars = text.chars().peekable();
    let indent = |out: &mut String, depth: usize| {
        out.push('\n');
        for _ in 0..depth {
            out.push_str("  ");
        }
    };
    while let Some(c) = chars.next() {
        if out.len() > limit || breaks >= lines {
            return None;
        }
        match c {
            '"' => {
                out.push(c);
                let mut escaped = false;
                for s in chars.by_ref() {
                    out.push(s);
                    if escaped {
                        escaped = false;
                    } else if s == '\\' {
                        escaped = true;
                    } else if s == '"' {
                        break;
                    }
                }
            }
            '{' | '[' => {
                while chars.peek().is_some_and(|n| n.is_whitespace()) {
                    chars.next();
                }
                let close = if c == '{' { '}' } else { ']' };
                if chars.peek() == Some(&close) {
                    chars.next();
                    out.push(c);
                    out.push(close);
                } else {
                    out.push(c);
                    depth += 1;
                    breaks += 1;
                    indent(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                breaks += 1;
                indent(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                breaks += 1;
                indent(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    (out.len() <= limit && breaks < lines).then_some(out)
}

/// `0 bytes`, `1 byte`, `1.5 KB`, `2.0 MB`.
pub fn size_words(bytes: u64) -> String {
    match bytes {
        1 => "1 byte".into(),
        0..=1023 => format!("{bytes} bytes"),
        1024..=1_048_575 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// `12 ms`, `1.25 s`.
pub fn time_words(time: Duration) -> String {
    if time < Duration::from_secs(1) {
        format!("{} ms", time.as_millis())
    } else {
        format!("{:.2} s", time.as_secs_f64())
    }
}

/// The response as text.
pub fn shown(response: &Response) -> String {
    let mut out = String::new();
    for url in &response.redirects {
        out.push_str(&format!("Redirected from {url}\n"));
    }
    out.push_str(&format!("{} {}", response.version, response.status));
    if !response.reason.is_empty() {
        out.push(' ');
        out.push_str(&response.reason);
    }
    out.push('\n');
    for (name, value) in &response.headers {
        out.push_str(&format!("{name}: {value}\n"));
    }
    out.push('\n');
    match &response.body {
        Body::Empty => {}
        Body::Text { text, json } => {
            let laid = json
                .then(|| pretty_json(text, MAX_LAID, MAX_LINES))
                .flatten();
            let text = laid.as_deref().unwrap_or(text);
            // Where the last line shown ends, when more follow.
            let cut = text
                .match_indices('\n')
                .nth(MAX_LINES - 1)
                .map(|(at, _)| at + 1)
                .filter(|at| *at < text.len());
            let shown = &text[..cut.unwrap_or(text.len())];
            out.push_str(shown);
            if !shown.ends_with('\n') {
                out.push('\n');
            }
            out.push('\n');
            if cut.is_some() {
                out.push_str(&format!(
                    "(the body is cut after {MAX_LINES} of its {} lines)\n",
                    text.lines().count()
                ));
            }
        }
        Body::Binary { len } => {
            out.push_str(&format!(
                "(a binary body of {}, not shown)\n\n",
                size_words(*len)
            ));
        }
    }
    if response.truncated {
        out.push_str(&format!(
            "(the body is cut at {})\n",
            size_words(response.size)
        ));
    }
    out.push_str(&format!(
        "{}, {}\n",
        time_words(response.elapsed),
        size_words(response.size)
    ));
    out
}

/// `12 ms, 7 bytes`: the line [`shown`] ends a response with.
fn is_trailer(line: &str) -> bool {
    let Some((time, size)) = line.split_once(", ") else {
        return false;
    };
    let number = |text: &str, units: &[&str]| {
        text.split_once(' ').is_some_and(|(n, unit)| {
            !n.is_empty()
                && n.chars().all(|c| c.is_ascii_digit() || c == '.')
                && units.contains(&unit)
        })
    };
    number(time, &["ms", "s"]) && number(size, &["byte", "bytes", "KB", "MB"])
}

/// The responses in a run's output (the launcher's, as the run tab holds
/// it) as one document in the request files' own form, for a tab that
/// shows them highlighted: each response's status line, its headers, a
/// blank line and its body, under a `### name` line where the run named
/// its requests (a run of a whole file). The request lines, the notes,
/// the redirects passed through and the time and size are left out.
/// `None` where the output holds no response.
///
/// The body is told from the lines after it by where the launcher prints
/// them: the time and size are a response's last line. A body that itself
/// holds such a line followed by a `###` line would end early in a run of
/// several requests; in a run of one it cannot.
pub fn response_document(output: &str) -> Option<String> {
    let lines: Vec<&str> = output.lines().collect();
    let many = lines.first().is_some_and(|l| l.starts_with("### "));
    let ends_at = |j: usize| {
        is_trailer(lines[j])
            && (j + 1 == lines.len()
                || (lines[j + 1].is_empty()
                    && (j + 2 == lines.len() || lines[j + 2].starts_with("### "))))
    };
    let mut out = String::new();
    let mut name: Option<&str> = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if many && line.starts_with("### ") {
            name = Some(line);
        }
        let opens = crate::parse::is_status_line(line)
            && (i == 0 || lines[i - 1].is_empty() || lines[i - 1].starts_with("Redirected from "));
        if !opens {
            i += 1;
            continue;
        }
        let mut end = None;
        let mut j = i + 1;
        while j < lines.len() {
            if ends_at(j) {
                end = Some(j);
                // One request: the output's last such line is the end.
                if many {
                    break;
                }
            }
            j += 1;
        }
        let Some(end) = end else {
            break;
        };
        let mut last = end;
        while last > i && lines[last - 1].starts_with("(the body is cut a") {
            last -= 1;
        }
        while last > i + 1 && lines[last - 1].is_empty() {
            last -= 1;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        if let Some(name) = name.take() {
            out.push_str(name);
            out.push('\n');
        }
        for line in &lines[i..last] {
            out.push_str(line);
            out.push('\n');
        }
        i = end + 1;
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runs_output_as_a_document_of_its_responses() {
        let one = "GET {{base}}/users\nThe handler script on line 3 is not run.\n\nRedirected from http://a/\nHTTP/1.1 200 OK\ncontent-type: application/json\n\n{\n  \"a\": \"1 ms, 2 bytes\"\n}\n\n12 ms, 7 bytes\n";
        assert_eq!(
            response_document(one).unwrap(),
            "HTTP/1.1 200 OK\ncontent-type: application/json\n\n{\n  \"a\": \"1 ms, 2 bytes\"\n}\n"
        );
        // A body that holds the launcher's own last line, and one cut.
        let echo = "GET http://h/echo\n\nHTTP/1.1 200 OK\nx: y\n\nHTTP/1.1 500 no\n\n3 ms, 1 byte\n\nmore\n\n(the body is cut at 2.0 KB)\n1.25 s, 2.0 KB\n";
        assert_eq!(
            response_document(echo).unwrap(),
            "HTTP/1.1 200 OK\nx: y\n\nHTTP/1.1 500 no\n\n3 ms, 1 byte\n\nmore\n"
        );
        // No body.
        assert_eq!(
            response_document(
                "GET http://h/\n\nHTTP/1.1 204 No Content\ndate: x\n\n1 ms, 0 bytes\n"
            )
            .unwrap(),
            "HTTP/1.1 204 No Content\ndate: x\n"
        );
        // A file's run: each response under its name; one not sent and
        // one not answered have none.
        let many = "### login\nPOST http://h/login\n\nHTTP/1.1 200 OK\na: b\n\nok\n\n2 ms, 2 bytes\n\n### a.http #2\nGET {{missing}}\nNot sent: no value for {{missing}}.\n\n### last\nGET http://h/x\n\nHTTP/1.1 404 Not Found\n\n1 ms, 0 bytes\n\n### gone\nGET http://h/y\n\nNo response: The connection failed\n";
        assert_eq!(
            response_document(many).unwrap(),
            "### login\nHTTP/1.1 200 OK\na: b\n\nok\n\n### last\nHTTP/1.1 404 Not Found\n"
        );
        assert_eq!(response_document("GET http://h/\n\nNo response: x\n"), None);
        assert_eq!(response_document(""), None);
        // What the document holds is no request to run.
        assert!(crate::parse::parse(&response_document(many).unwrap())
            .requests
            .is_empty());
        assert!(is_trailer("1.25 s, 2.0 KB") && is_trailer("0 ms, 1 byte"));
        assert!(!is_trailer("12 ms, 7 bytes later") && !is_trailer("ms, bytes"));
    }

    #[test]
    fn json_is_laid_out_without_changing_a_token() {
        assert_eq!(
            pretty_json(r#"{"b":1,"a":[1.50,{"x":"a,b:{}\"]"}],"e":{},"l":[ ],"n":null,"big":123456789012345678901234567890}"#, 1 << 20, 100)
                .unwrap(),
            "{\n  \"b\": 1,\n  \"a\": [\n    1.50,\n    {\n      \"x\": \"a,b:{}\\\"]\"\n    }\n  ],\n  \"e\": {},\n  \"l\": [],\n  \"n\": null,\n  \"big\": 123456789012345678901234567890\n}"
        );
        assert_eq!(pretty_json("  7 ", 1 << 20, 100).unwrap(), "7");
        assert_eq!(
            pretty_json("{\n  \"a\": 1\n}", 1 << 20, 100).unwrap(),
            "{\n  \"a\": 1\n}"
        );
        assert!(pretty_json("{", 1 << 20, 100).is_none());
        assert!(pretty_json("plain", 1 << 20, 100).is_none());
    }

    #[test]
    fn a_layout_past_the_bound_is_the_body_as_received() {
        // 3000 levels: the blanks alone would be 18 MB.
        let nested = |depth: usize| format!("{}1{}", "[".repeat(depth), "]".repeat(depth));
        assert!(pretty_json(&nested(100), 1 << 20, 1000).unwrap().len() > 10_000);
        // The checker itself refuses the deepest; what it takes is bounded.
        let wide = format!(
            "{}{}1{}",
            "[".repeat(100),
            "1,".repeat(100_000),
            "]".repeat(100)
        );
        assert!(is_json(&wide));
        assert!(pretty_json(&wide, MAX_LAID, usize::MAX).is_none());
        assert!(pretty_json("[1,2,3]", 1000, 4).is_none());
        assert!(pretty_json("[1,2,3]", 1000, 5).is_some());
        assert!(pretty_json("[1,2,3]", 10, 5).is_none());
        let mut response = Response {
            version: "HTTP/1.1".into(),
            status: 200,
            reason: "OK".into(),
            headers: Vec::new(),
            body: Body::Text {
                text: wide.clone(),
                json: true,
            },
            elapsed: Duration::from_millis(12),
            size: wide.len() as u64,
            truncated: false,
            redirects: Vec::new(),
        };
        let text = shown(&response);
        assert!(text.len() < wide.len() + 200 && text.contains(&wide));

        // A body of too many lines is cut, and the tab says so; the
        // document made of it holds the lines alone.
        response.truncated = true;
        response.body = Body::Text {
            text: "x\n".repeat(MAX_LINES + 5),
            json: false,
        };
        let text = shown(&response);
        assert!(text.contains(&format!(
            "\nx\n\n(the body is cut after 200000 of its 200005 lines)\n(the body is cut at {})\n12 ms, ",
            size_words(response.size)
        )));
        let document = response_document(&format!("GET http://h/\n\n{text}")).unwrap();
        assert_eq!(document.lines().filter(|l| *l == "x").count(), MAX_LINES);
        assert!(document.ends_with("x\nx\n"));
        response.body = Body::Text {
            text: "x\n".repeat(MAX_LINES),
            json: false,
        };
        assert!(!shown(&response).contains("of its"));
    }

    #[test]
    fn a_response_as_text() {
        let mut response = Response {
            version: "HTTP/1.1".into(),
            status: 200,
            reason: "OK".into(),
            headers: vec![("content-type".into(), "application/json".into())],
            body: Body::Text {
                text: "{\"a\":1}".into(),
                json: true,
            },
            elapsed: Duration::from_millis(12),
            size: 7,
            truncated: false,
            redirects: vec!["http://a/".into()],
        };
        assert_eq!(
            shown(&response),
            "Redirected from http://a/\nHTTP/1.1 200 OK\ncontent-type: application/json\n\n{\n  \"a\": 1\n}\n\n12 ms, 7 bytes\n"
        );
        response.redirects.clear();
        response.body = Body::Binary { len: 2048 };
        response.size = 2048;
        response.elapsed = Duration::from_millis(1250);
        response.truncated = true;
        assert_eq!(
            shown(&response),
            "HTTP/1.1 200 OK\ncontent-type: application/json\n\n(a binary body of 2.0 KB, not shown)\n\n(the body is cut at 2.0 KB)\n1.25 s, 2.0 KB\n"
        );
        response.body = Body::Empty;
        response.truncated = false;
        response.size = 0;
        response.status = 204;
        response.reason = "No Content".into();
        assert!(shown(&response).ends_with("\n\n1.25 s, 0 bytes\n"));
        assert_eq!(size_words(1), "1 byte");
        assert_eq!(size_words(3 * 1_048_576), "3.0 MB");
    }
}
