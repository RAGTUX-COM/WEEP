//! WEEP's own run.json type `weep.http`: a request file's request as a
//! run configuration, and the rows a request file's run icons start.
//!
//! ```json
//! { "type": "weep.http", "name": "login", "file": "api/users.http",
//!   "request": "login", "environmentName": "dev" }
//! ```
//!
//! `file` is relative to the workspace's root. `request` is a request's
//! name or `#3` for the third; without it every request of the file runs
//! in order. `environmentName` names one of the file's environments
//! (`environment` is Fleet's field for a row's variables); without it the
//! workspace's chosen one is used (the app adds it at the start).

use crate::call::Call;
use crate::parse::{self, HttpFile, Pick, Request};
use serde_json::{json, Value};
use std::ops::Range;
use std::path::Path;

pub const TYPE: &str = "weep.http";

pub fn is_row(kind: &str) -> bool {
    kind == TYPE
}

/// A row's own fields, variables already expanded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fields {
    pub file: Option<String>,
    pub request: Option<String>,
    pub environment: Option<String>,
}

/// The launcher's call a row makes.
pub fn call(fields: &Fields, root: &Path) -> Result<Call, String> {
    let file = fields
        .file
        .as_deref()
        .ok_or("A weep.http row needs \"file\": the request file, relative to the workspace")?;
    let file = root.join(file);
    // A request file outside the workspace is its own folder's: its
    // environment files are that folder's, a `< file` body may be a file
    // in or under it, and the workspace's files are none of its.
    let root = match file.parent() {
        Some(own) if !file.starts_with(root) => own,
        _ => root,
    };
    Ok(Call {
        root: root.to_path_buf(),
        file,
        request: fields.request.as_deref().map(Pick::parse),
        environment: fields.environment.clone(),
        ..Call::default()
    })
}

/// The file as a row names it: relative to the root with `/` where it is
/// inside, else whole.
fn file_field(path: &Path, root: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rel) => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => path.display().to_string(),
    }
}

/// What a request's row and tab are called: its name, else the file's
/// name and its place. Never its address, which may carry a value.
pub fn row_name(path: &Path, request: &Request) -> String {
    match &request.name {
        Some(name) => name.text.clone(),
        None => format!(
            "{} #{}",
            path.file_name().unwrap_or_default().to_string_lossy(),
            request.number
        ),
    }
}

/// The row that runs `request` of the file at `path`.
pub fn row(path: &Path, root: &Path, file: &HttpFile, request: &Request) -> Value {
    row_of(path, root, request, &file.pick_of(request))
}

fn row_of(path: &Path, root: &Path, request: &Request, pick: &Pick) -> Value {
    json!({
        "type": TYPE,
        "name": row_name(path, request),
        "file": file_field(path, root),
        "request": pick.text(),
    })
}

/// A request file's run icons: each request's line with the row it
/// starts. Reads `text` alone and starts nothing.
pub fn places(path: &Path, root: &Path, text: &str) -> Vec<(Range<usize>, Value)> {
    let file = parse::parse(text);
    file.requests
        .iter()
        .zip(file.picks())
        .map(|(request, pick)| (request.line.clone(), row_of(path, root, request, &pick)))
        .collect()
}

/// The request a row in no file was started for, as its file was then: a
/// row says `#2`, and by the time it runs again another request may be the
/// second.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Started {
    /// Its place then, from 1.
    number: usize,
    /// Each of the file's requests then, by its name and its text.
    marks: Vec<u64>,
}

/// Each request's name and text as a number.
fn marks(text: &str, file: &HttpFile) -> Vec<u64> {
    use std::hash::{Hash, Hasher};
    let mut chars = text.char_indices();
    let mut at = 0;
    // The byte of char `to`; the requests come in the text's order.
    let mut byte = |to: usize| {
        let step = to - at;
        at = to;
        let mut ahead = chars.clone();
        if step > 0 {
            chars.nth(step - 1);
            ahead = chars.clone();
        }
        ahead.next().map_or(text.len(), |(b, _)| b)
    };
    file.requests
        .iter()
        .map(|request| {
            let (from, to) = (byte(request.range.start), byte(request.range.end));
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            request.name.as_ref().map(|n| &n.text).hash(&mut hasher);
            text[from..to].hash(&mut hasher);
            hasher.finish()
        })
        .collect()
}

/// The key a started row keeps its [`Started`] under: such a row is in
/// memory alone, never in run.json.
const STARTED: &str = "weep.started";

impl Started {
    /// Kept with the row's other `fields`.
    pub fn keep(&self, fields: &mut serde_json::Map<String, Value>) {
        let kept = json!({"number": self.number, "marks": self.marks});
        fields.insert(STARTED.to_string(), kept);
    }

    /// What [`Started::keep`] kept.
    pub fn kept(fields: &serde_json::Map<String, Value>) -> Option<Started> {
        let kept = fields.get(STARTED)?;
        let marks = kept.get("marks")?.as_array()?;
        Some(Started {
            number: usize::try_from(kept.get("number")?.as_u64()?).ok()?,
            marks: marks.iter().map(Value::as_u64).collect::<Option<_>>()?,
        })
    }

    /// The request that `request` (a row's field) names in the file's
    /// `text` now.
    pub fn of(text: &str, request: &str) -> Option<Started> {
        let file = parse::parse(text);
        let number = file.pick(&Pick::parse(request))?.number;
        Some(Started {
            number,
            marks: marks(text, &file),
        })
    }

    /// The same request's place in the file's text as it is now, itself
    /// perhaps edited; `None` where it is gone, or cannot be told from
    /// another.
    pub fn place_in(&self, text: &str, request: &str) -> Option<usize> {
        let file = parse::parse(text);
        if let Pick::Name(name) = Pick::parse(request) {
            let mut named = file
                .requests
                .iter()
                .filter(|r| r.name.as_ref().is_some_and(|n| n.text == name));
            if let (Some(one), None) = (named.next(), named.next()) {
                return Some(one.number);
            }
        }
        moved(&self.marks, &marks(text, &file), self.number)
    }

    /// The row that runs it as the file's `text` is now.
    pub fn row_in(&self, path: &Path, root: &Path, text: &str, request: &str) -> Option<Value> {
        let number = self.place_in(text, request)?;
        let file = parse::parse(text);
        let found = file.pick(&Pick::Number(number))?;
        Some(row(path, root, &file, found))
    }
}

/// Where request `number` of `old` stands in `new`: counted from the
/// unchanged ones before it or after it, else found among the changed
/// ones by its text, else the changed one in its place where none of them
/// is only moved.
fn moved(old: &[u64], new: &[u64], number: usize) -> Option<usize> {
    let ix = number.checked_sub(1).filter(|ix| *ix < old.len())?;
    let same = |(a, b): &(&u64, &u64)| a == b;
    let before = old.iter().zip(new).take_while(same).count();
    let after = old[before..]
        .iter()
        .rev()
        .zip(new[before..].iter().rev())
        .take_while(same)
        .count();
    if ix < before {
        return Some(number);
    }
    if ix >= old.len() - after {
        return Some(new.len() - (old.len() - ix) + 1);
    }
    let was = &old[before..old.len() - after];
    let is = &new[before..new.len() - after];
    let mut found = (0..is.len()).filter(|j| is[*j] == old[ix]);
    match (found.next(), found.next()) {
        (Some(j), None) => return Some(before + j + 1),
        (Some(_), Some(_)) => return None,
        (None, _) => {}
    }
    let old_ones: std::collections::HashSet<&u64> = was.iter().collect();
    let in_place = was.len() == is.len()
        && was
            .iter()
            .zip(is)
            .all(|(a, b)| a == b || !old_ones.contains(b));
    in_place.then_some(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_found_again_after_its_file_changed() {
        let text = |requests: &[&str]| -> String {
            requests
                .iter()
                .map(|r| format!("###\nGET http://h/{r}\nÄ: ü\n\nbody {r}\n\n"))
                .collect()
        };
        let before = text(&["a", "b", "c"]);
        let started = Started::of(&before, "#2").unwrap();
        let now = |requests: &[&str]| started.place_in(&text(requests), "#2");
        assert_eq!(now(&["a", "b", "c"]), Some(2));
        // Others before it: its place moves, `#2` is another's.
        assert_eq!(now(&["new", "a", "b", "c"]), Some(3));
        assert_eq!(now(&["b", "c"]), Some(1));
        assert_eq!(now(&["a", "b"]), Some(2));
        assert_eq!(now(&["a", "new", "b", "other"]), Some(3));
        assert_eq!(now(&["c", "a", "b"]), Some(3));
        // Itself edited, alone or with others.
        assert_eq!(now(&["a", "edited", "c"]), Some(2));
        assert_eq!(now(&["a2", "b2", "c2"]), Some(2));
        // Gone, though there is a second request.
        assert_eq!(now(&["a", "c"]), None);
        assert_eq!(now(&["new", "a", "c"]), None);
        assert_eq!(now(&["a"]), None);
        assert_eq!(now(&[]), None);
        // Kept with the row between its starts.
        let mut fields = serde_json::Map::new();
        assert_eq!(Started::kept(&fields), None);
        started.keep(&mut fields);
        assert_eq!(Started::kept(&fields).as_ref(), Some(&started));
        // The row of where it is now.
        let path = Path::new("/w/a.http");
        let row = started
            .row_in(path, Path::new("/w"), &text(&["new", "a", "b", "c"]), "#2")
            .unwrap();
        assert_eq!(row["request"], "#3");
        assert_eq!(row["name"], "a.http #3");
        // By a name, wherever it is; one given twice is told by its place.
        let started = Started::of("### x\nGET http://h/1\n", "x").unwrap();
        assert_eq!(
            started.place_in("GET http://h/2\n### x\nGET http://h/3\n", "x"),
            Some(2)
        );
        assert_eq!(
            started.place_in("### x\nGET http://h/2\n### x\nGET http://h/1\n", "x"),
            Some(2)
        );
        assert_eq!(started.place_in("", "x"), None);
        assert_eq!(Started::of("GET http://h/1\n", "#2"), None);
    }

    #[test]
    fn a_files_requests_as_rows() {
        let root = Path::new("/w");
        let path = root.join("api").join("users.http");
        let text = "### login\nPOST http://h/login\n\n###\nGET http://h/{{token}}\n";
        let found = places(&path, root, text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].0, 10..29);
        assert_eq!(
            found[0].1,
            json!({"type": "weep.http", "name": "login", "file": "api/users.http", "request": "login"})
        );
        // No name: the file's name and the place, never the address.
        assert_eq!(
            found[1].1,
            json!({"type": "weep.http", "name": "users.http #2", "file": "api/users.http", "request": "#2"})
        );
    }

    #[test]
    fn a_row_as_the_launchers_call() {
        let root = Path::new("/w");
        let fields = Fields {
            file: Some("api/users.http".into()),
            request: Some("#2".into()),
            environment: Some("dev".into()),
        };
        let call = call(&fields, root).unwrap();
        assert_eq!(call.file, root.join("api/users.http"));
        assert_eq!(call.request, Some(Pick::Number(2)));
        assert_eq!(call.environment.as_deref(), Some("dev"));
        // A file outside the workspace runs in its own folder.
        let outside = Fields {
            file: Some("/elsewhere/api/a.http".into()),
            ..Fields::default()
        };
        let call = super::call(&outside, root).unwrap();
        assert_eq!(call.file, Path::new("/elsewhere/api/a.http"));
        assert_eq!(call.root, Path::new("/elsewhere/api"));
        assert_eq!(
            places(Path::new("/elsewhere/api/a.http"), root, "GET http://h/\n")[0].1["file"],
            "/elsewhere/api/a.http"
        );
        assert!(super::call(&Fields::default(), root)
            .unwrap_err()
            .contains("\"file\""));
        assert!(is_row("weep.http"));
        assert!(!is_row("command"));
    }
}
