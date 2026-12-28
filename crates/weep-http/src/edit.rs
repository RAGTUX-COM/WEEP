//! Editing help for a request file, as plain functions over its text:
//! what completes at a caret (a `{{variable}}`'s name, a method, a
//! header's name, a few headers' values), the `{{name}}` a caret is in
//! and where the file declares it, and the names nothing gives a value.
//!
//! Names only: an environment's variables are offered and checked by
//! their names, and no function here returns a value of one.

use crate::env::Variables;
use crate::parse::{self, BodyPart};
use crate::resolve;
use std::collections::HashSet;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    /// A variable of the chosen environment.
    Environment,
    /// An in-place variable of the file (`@name = value`).
    InPlace,
    /// `$uuid` and its kin.
    Dynamic,
    Method,
    Header,
    Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    pub kind: ItemKind,
    /// What is put in the replaced chars' place.
    pub insert: String,
    /// A word beside the label: where a variable comes from.
    pub detail: Option<&'static str>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Completion {
    /// The chars typed so far of what is completed; of a `{{name}}` the
    /// rest too, with its closing braces.
    pub replace: Range<usize>,
    pub items: Vec<Item>,
}

/// The header names offered: the common request headers.
pub const HEADERS: &[&str] = &[
    "Accept",
    "Accept-Charset",
    "Accept-Encoding",
    "Accept-Language",
    "Authorization",
    "Cache-Control",
    "Connection",
    "Content-Disposition",
    "Content-Encoding",
    "Content-Length",
    "Content-Type",
    "Cookie",
    "Host",
    "If-Match",
    "If-Modified-Since",
    "If-None-Match",
    "If-Unmodified-Since",
    "Origin",
    "Pragma",
    "Range",
    "Referer",
    "User-Agent",
    "X-Requested-With",
];

/// The media types offered after `Content-Type:` and `Accept:`.
pub const MEDIA_TYPES: &[&str] = &[
    "application/json",
    "application/x-www-form-urlencoded",
    "application/xml",
    "application/octet-stream",
    "application/graphql",
    "application/x-ndjson",
    "multipart/form-data; boundary=",
    "text/plain",
    "text/html",
    "text/xml",
    "text/csv",
];

/// The values offered after a header's colon.
fn values_of(header: &str) -> &'static [&'static str] {
    match header.to_ascii_lowercase().as_str() {
        "content-type" | "accept" => MEDIA_TYPES,
        "authorization" => &["Basic ", "Bearer ", "Digest "],
        "accept-encoding" | "content-encoding" => &["gzip", "identity"],
        "cache-control" => &["no-cache", "no-store", "max-age=0"],
        "connection" => &["close", "keep-alive"],
        _ => &[],
    }
}

/// Where a line stands in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Zone {
    /// Where a request's first line may be written.
    Top,
    /// Under a request's first line, down to the blank line.
    Headers,
    Body,
}

/// The zone of row `row`, by the lines above it (the parser's states, a
/// line at a time).
fn zone(lines: &[&str], row: usize) -> Zone {
    let mut zone = Zone::Top;
    let mut script = false;
    for line in lines.iter().take(row) {
        let t = line.trim_start();
        if script {
            script = !t.contains("%}");
            continue;
        }
        if line.starts_with("###") {
            zone = Zone::Top;
            continue;
        }
        match zone {
            Zone::Top => {
                let variable = t.strip_prefix('@').is_some_and(|rest| rest.contains('='));
                if t.starts_with('<') && t.contains("{%") {
                    script = !t.contains("%}");
                } else if !(t.is_empty() || t.starts_with('#') || t.starts_with("//") || variable) {
                    zone = Zone::Headers;
                }
            }
            Zone::Headers if t.is_empty() => zone = Zone::Body,
            _ => {}
        }
    }
    zone
}

/// The row of char `caret`, the char its line starts at and the line's
/// text up to the caret and after it.
fn line_at(text: &str, caret: usize) -> (usize, usize, String, String) {
    let mut row = 0;
    let mut start = 0;
    let mut before = String::new();
    let mut after = String::new();
    for (i, c) in text.chars().enumerate() {
        if i < caret {
            if c == '\n' {
                row += 1;
                start = i + 1;
                before.clear();
            } else {
                before.push(c);
            }
        } else if c == '\n' {
            break;
        } else {
            after.push(c);
        }
    }
    (row, start, before, after)
}

fn header_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c)
}

/// What completes at char `caret` of a request file's `text`.
/// `environment` is the chosen one's variables, read for their names.
pub fn complete(text: &str, caret: usize, environment: Option<&Variables>) -> Completion {
    let (row, _, before, after) = line_at(text, caret);
    if before.starts_with("###") {
        return Completion::default();
    }
    let count = |s: &str| s.chars().count();

    // Inside `{{`: a variable's name.
    if let Some(open) = before.rfind("{{") {
        let typed = &before[open + 2..];
        if !typed.contains("}}") && !typed.contains('{') {
            let name = typed.trim_start();
            // What is replaced after the caret: up to the braces' end where
            // they are closed (the rest of a name, blanks), so that the
            // caret ends up after them.
            let rest = after.split_once("}}").map(|(rest, _)| rest);
            let rest = rest.filter(|r| !r.contains('{') && r.split_whitespace().count() <= 1);
            let blanks = rest.map_or("", |r| &r[r.trim_end().len()..]);
            let close = format!("{blanks}}}}}");
            let end = caret + rest.map_or(0, |r| count(r) + 2);
            let item = |label: &str, kind, detail| Item {
                label: label.to_string(),
                kind,
                insert: format!("{label}{close}"),
                detail: Some(detail),
            };
            let mut items: Vec<Item> = Vec::new();
            for label in environment.map(Variables::names).unwrap_or_default() {
                items.push(item(label, ItemKind::Environment, "environment"));
            }
            let file = parse::parse(text);
            let mut seen: HashSet<String> = items.iter().map(|i| i.label.clone()).collect();
            for variable in &file.variables {
                let label = variable.name.text.as_str();
                if seen.insert(label.to_string()) {
                    items.push(item(label, ItemKind::InPlace, "in this file"));
                }
            }
            for label in resolve::DYNAMIC {
                items.push(item(label, ItemKind::Dynamic, "dynamic"));
            }
            return Completion {
                replace: caret - count(name)..end,
                items,
            };
        }
    }

    let lines: Vec<&str> = text.split('\n').collect();
    match zone(&lines, row) {
        Zone::Top => {
            // A request's first word.
            let word = before.trim_start();
            if !word.chars().all(|c| c.is_ascii_uppercase()) {
                return Completion::default();
            }
            let space = if after.starts_with([' ', '\t']) {
                ""
            } else {
                " "
            };
            Completion {
                replace: caret - count(word)..caret,
                items: parse::METHODS
                    .iter()
                    .map(|method| Item {
                        label: method.to_string(),
                        kind: ItemKind::Method,
                        insert: format!("{method}{space}"),
                        detail: None,
                    })
                    .collect(),
            }
        }
        Zone::Headers => {
            // An indented line is the address going on.
            if before.starts_with([' ', '\t']) || before.starts_with('#') {
                return Completion::default();
            }
            if let Some((name, value)) = before.split_once(':') {
                let typed = value.trim_start();
                return Completion {
                    replace: caret - count(typed)..caret,
                    items: values_of(name.trim())
                        .iter()
                        .map(|value| Item {
                            label: value.trim_end().to_string(),
                            kind: ItemKind::Value,
                            insert: value.to_string(),
                            detail: None,
                        })
                        .collect(),
                };
            }
            if !before.chars().all(header_name_char) {
                return Completion::default();
            }
            let colon = if after.trim_start().starts_with(':') {
                ""
            } else {
                ": "
            };
            Completion {
                replace: caret - count(&before)..caret,
                items: HEADERS
                    .iter()
                    .map(|name| Item {
                        label: name.to_string(),
                        kind: ItemKind::Header,
                        insert: format!("{name}{colon}"),
                        detail: None,
                    })
                    .collect(),
            }
        }
        Zone::Body => Completion::default(),
    }
}

/// A `{{name}}` in the text: the name as written (trimmed) and the chars
/// from the first brace to the last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    pub name: String,
    pub range: Range<usize>,
}

/// The `{{name}}`s among chars `range` of `chars`.
fn uses_in(chars: &[char], range: Range<usize>, out: &mut Vec<Use>) {
    let end = range.end.min(chars.len());
    let mut i = range.start;
    while i + 1 < end {
        if chars[i] == '{' && chars[i + 1] == '{' {
            let mut j = i + 2;
            while j + 1 < end && !(chars[j] == '}' && chars[j + 1] == '}') && chars[j] != '\n' {
                j += 1;
            }
            if j + 1 < end && chars[j] == '}' {
                let name: String = chars[i + 2..j].iter().collect();
                let name = name.trim().to_string();
                if !name.is_empty() {
                    out.push(Use {
                        name,
                        range: i..j + 2,
                    });
                }
                i = j + 2;
                continue;
            }
            // No end on this line: none of its braces before `j` has one.
            i = j;
            continue;
        }
        i += 1;
    }
}

/// Every `{{name}}` a request of the file would have filled in: in the
/// addresses, the headers, the bodies typed in place and their file
/// paths, and the in-place variables' values. Not in comments or scripts.
pub fn uses(text: &str) -> Vec<Use> {
    let chars: Vec<char> = text.chars().collect();
    let file = parse::parse(text);
    let mut out = Vec::new();
    for variable in &file.variables {
        uses_in(&chars, variable.value.range.clone(), &mut out);
    }
    for request in &file.requests {
        uses_in(&chars, request.line.clone(), &mut out);
        // An address over several lines.
        if request.target.range.end > request.line.end {
            uses_in(&chars, request.line.end..request.target.range.end, &mut out);
        }
        for header in &request.headers {
            uses_in(&chars, header.value.range.clone(), &mut out);
        }
        for part in &request.body {
            match part {
                BodyPart::Text(text) => uses_in(&chars, text.range.clone(), &mut out),
                BodyPart::File { path, .. } => uses_in(&chars, path.range.clone(), &mut out),
            }
        }
    }
    out.sort_by_key(|u| u.range.start);
    out.dedup();
    out
}

/// The `{{name}}` char `caret` is in or at an end of.
pub fn use_at(text: &str, caret: usize) -> Option<Use> {
    let (_, start, before, after) = line_at(text, caret);
    let chars: Vec<char> = before.chars().chain(after.chars()).collect();
    let mut found = Vec::new();
    uses_in(&chars, 0..chars.len(), &mut found);
    let at = caret - start;
    found
        .into_iter()
        .find(|u| u.range.start <= at && at <= u.range.end)
        .map(|u| Use {
            name: u.name,
            range: u.range.start + start..u.range.end + start,
        })
}

/// The chars of the name in the file's own `@name = value` line that
/// gives `name` its value: the last one written, as the resolver reads.
pub fn declared_in_file(text: &str, name: &str) -> Option<Range<usize>> {
    parse::parse(text)
        .variables
        .iter()
        .rev()
        .find(|v| v.name.text == name)
        .map(|v| v.name.range.clone())
}

/// A `{{name}}` nothing gives a value, with the words for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unresolved {
    pub range: Range<usize>,
    pub message: String,
}

/// The `{{name}}`s of `text` that a request run now would be refused
/// for: no dynamic variable of that name, no in-place one, none in the
/// chosen environment (`environment`: its name and variables).
pub fn unresolved(text: &str, environment: Option<(&str, &Variables)>) -> Vec<Unresolved> {
    let file = parse::parse(text);
    let in_place: HashSet<&str> = file
        .variables
        .iter()
        .map(|v| v.name.text.as_str())
        .collect();
    uses(text)
        .into_iter()
        .filter_map(|used| {
            let name = used.name.as_str();
            let message = if name.starts_with('$') {
                if resolve::is_dynamic(name) {
                    return None;
                }
                format!("{{{{{name}}}}} is no dynamic variable WEEP knows")
            } else {
                if in_place.contains(name)
                    || environment.is_some_and(|(_, variables)| variables.get(name).is_some())
                {
                    return None;
                }
                match environment {
                    Some((chosen, _)) => format!(
                        "No value for {{{{{name}}}}}: the file has no \"@{name} = …\" line and the environment \"{chosen}\" has no such variable"
                    ),
                    None => format!(
                        "No value for {{{{{name}}}}}: the file has no \"@{name} = …\" line and no environment is chosen"
                    ),
                }
            };
            Some(Unresolved {
                range: used.range,
                message,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn environment() -> Variables {
        let mut variables = Variables::default();
        variables.insert("base", json!("http://h"), false);
        variables.insert("token", json!("s3cret"), true);
        variables.insert("client", json!({"id": 7}), false);
        variables.insert(
            crate::env::SSL,
            json!({"verifyHostCertificate": false}),
            true,
        );
        variables
    }

    /// `text` with `|` where the caret is.
    fn at(text: &str) -> (String, usize) {
        let caret = text.chars().position(|c| c == '|').unwrap();
        (text.replacen('|', "", 1), caret)
    }

    fn labels(completion: &Completion) -> Vec<&str> {
        completion.items.iter().map(|i| i.label.as_str()).collect()
    }

    #[test]
    fn a_variables_name_completes_from_the_environment_the_file_and_the_dynamic_ones() {
        let env = environment();
        let (text, caret) = at("@host = h\n@base = b\nGET {{ba|\n");
        let done = complete(&text, caret, Some(&env));
        assert_eq!(done.replace, caret - 2..caret);
        let names = labels(&done);
        // The environment's first, by name; the file's own after, one
        // the environment has too only once; never the TLS block.
        assert_eq!(names[..4], ["base", "client", "token", "host"]);
        assert!(names.contains(&"$uuid") && names.contains(&"$random.integer"));
        assert!(!names.contains(&"SSLConfiguration"));
        assert_eq!(done.items[0].insert, "base}}");
        assert_eq!(done.items[0].detail, Some("environment"));
        assert_eq!(done.items[3].kind, ItemKind::InPlace);
        // No value is anywhere in what is offered.
        assert!(!format!("{done:?}").contains("s3cret"));
        // Before closing braces these are taken in, so the caret goes after
        // them; the blanks before them stay, the rest of a name goes.
        let taken = |marked: &str| {
            let (text, caret) = at(marked);
            let done = complete(&text, caret, Some(&env));
            let chars: Vec<char> = text.chars().collect();
            let part = |r: Range<usize>| chars[r].iter().collect::<String>();
            let (from, to) = (done.replace.start, done.replace.end);
            let insert = &done.items[0].insert;
            format!("{}{insert}|{}", part(0..from), part(to..chars.len()))
        };
        assert_eq!(taken("GET {{|}}/x\n"), "GET {{base}}|/x\n");
        assert_eq!(taken("GET {{ b| }} {{x}}\n"), "GET {{ base }}| {{x}}\n");
        assert_eq!(taken("GET {{b|ar}}/x\n"), "GET {{base}}|/x\n");
        // Not another name's braces.
        assert_eq!(taken("GET {{b| {{x}}\n"), "GET {{base}}| {{x}}\n");
        assert_eq!(taken("GET {{b|/a b}}\n"), "GET {{base}}|/a b}}\n");
        // In a header and a body.
        let (text, caret) = at("GET http://h\nX-A: {{|}}\n");
        assert_eq!(complete(&text, caret, Some(&env)).items[0].insert, "base}}");
        let (text, caret) = at("POST http://h\n\n{\"a\": \"{{to|\"}\n");
        let done = complete(&text, caret, None);
        assert_eq!(done.replace, caret - 2..caret);
        assert_eq!(labels(&done)[0], "$uuid");
        // A closed one is no place for a name.
        let (text, caret) = at("GET http://h/{{a}}|\n");
        assert!(complete(&text, caret, Some(&env)).items.is_empty());
    }

    #[test]
    fn methods_headers_and_their_values_complete_where_they_stand() {
        let (text, caret) = at("### a\nPO|\n");
        let done = complete(&text, caret, None);
        assert_eq!(done.replace, caret - 2..caret);
        assert!(labels(&done).contains(&"POST"));
        assert_eq!(done.items[0].insert, "GET ");
        let (text, caret) = at("| http://h\n");
        assert_eq!(complete(&text, caret, None).items[0].insert, "GET");
        // An address being typed is no method.
        let (text, caret) = at("http://h|\n");
        assert!(complete(&text, caret, None).items.is_empty());

        let (text, caret) = at("GET http://h\nCont|\n");
        let done = complete(&text, caret, None);
        assert_eq!(done.replace, caret - 4..caret);
        let content_type = done
            .items
            .iter()
            .find(|i| i.label == "Content-Type")
            .unwrap();
        assert_eq!(content_type.insert, "Content-Type: ");
        assert_eq!(content_type.kind, ItemKind::Header);
        let (text, caret) = at("GET http://h\nAccept: a\nContent-Type: app|\n\n{}\n");
        let done = complete(&text, caret, None);
        assert_eq!(done.replace, caret - 3..caret);
        assert_eq!(labels(&done)[0], "application/json");
        let (text, caret) = at("GET http://h\nAuthorization: |\n");
        assert_eq!(complete(&text, caret, None).items[1].insert, "Bearer ");
        let (text, caret) = at("GET http://h\nX-Mine: |\n");
        assert!(complete(&text, caret, None).items.is_empty());

        // Not in an address's second line, a comment, a body, a
        // separator, nor under a script.
        for text in [
            "GET http://h\n  ?a=|\n",
            "GET http://h\n# Cont|\n",
            "GET http://h\n\nCont|\n",
            "### Cont|\n",
        ] {
            let (text, caret) = at(text);
            assert!(complete(&text, caret, None).items.is_empty(), "{text}");
        }
        // After a body's `###` and under a script a request starts again.
        let (text, caret) = at("GET http://h\n\nbody\n###\n< {%\n x\n%}\nG|\n");
        assert!(labels(&complete(&text, caret, None)).contains(&"GET"));
    }

    #[test]
    fn a_name_nothing_gives_is_found_with_its_chars() {
        let env = environment();
        let text = "@host = {{base}}/x\n# {{in_a_comment}}\nGET {{host}}/{{missing}}\n  ?t={{token}}&i={{client.id}}\nX-A: {{$uuid}} {{$nope}} {{$env.HOME}}\n\n{\"a\": \"{{ gone }}\"}\n< ./{{dir}}/a.json\n> {% client.log(\"{{in_a_script}}\") %}\n";
        let found = unresolved(text, Some(("dev", &env)));
        let names: Vec<String> = found
            .iter()
            .map(|u| {
                text.chars()
                    .skip(u.range.start)
                    .take(u.range.len())
                    .collect()
            })
            .collect();
        assert_eq!(names, ["{{missing}}", "{{$nope}}", "{{ gone }}", "{{dir}}"]);
        assert_eq!(
            found[0].message,
            "No value for {{missing}}: the file has no \"@missing = …\" line and the environment \"dev\" has no such variable"
        );
        assert_eq!(
            found[1].message,
            "{{$nope}} is no dynamic variable WEEP knows"
        );
        // With no environment its names are missing too, and said so.
        let found = unresolved(text, None);
        assert_eq!(found.len(), 7);
        assert!(found[0].message.ends_with("and no environment is chosen"));
        assert!(unresolved("GET http://h/{{$random.integer(1, 5)}}\n", None).is_empty());
        // Half-typed text is no finding.
        assert!(unresolved("GET http://h/{{\nX: {{a\n", None).is_empty());
        assert_eq!(unresolved("GET http://h/{{a\nX: {{b}}\n", None).len(), 1);
        // A long line of braces nothing closes is read once.
        let started = std::time::Instant::now();
        let braces = format!("GET http://h/{}\n", "{".repeat(400_000));
        assert!(unresolved(&braces, None).is_empty());
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
    }

    #[test]
    fn the_name_at_a_caret_and_its_line_in_the_file() {
        let (text, caret) = at("@host = a\n@host = b\nGET http://{{ ho|st }}/x{{other}}\n");
        let used = use_at(&text, caret).unwrap();
        assert_eq!(used.name, "host");
        let written: String = text
            .chars()
            .skip(used.range.start)
            .take(used.range.len())
            .collect();
        assert_eq!(written, "{{ host }}");
        // The last line written is the one a request reads.
        let declared = declared_in_file(&text, "host").unwrap();
        assert_eq!(declared, 11..15);
        assert!(declared_in_file(&text, "other").is_none());
        let (text, caret) = at("GET http://h/x|{{other}}\n");
        assert_eq!(use_at(&text, caret).unwrap().name, "other");
        let (text, caret) = at("GET http://h/|x{{other}}\n");
        assert!(use_at(&text, caret).is_none());
    }
}
