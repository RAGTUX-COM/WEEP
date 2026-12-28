//! Where a Dockerfile and a Compose file start something: small tolerant
//! readers, chars in and chars out. Neither is a parser of its language.

use serde_json::{json, Value};
use std::ops::Range;
use std::path::Path;

/// A place and the run.json row it starts.
pub type Place = (Range<usize>, Value);

/// The text's lines with the char each begins at, their ends cut.
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    text.split_inclusive('\n').map(move |line| {
        let start = at;
        at += line.chars().count();
        (start, line.trim_end_matches(['\n', '\r']))
    })
}

fn leading(line: &str) -> usize {
    line.chars().take_while(|c| c.is_whitespace()).count()
}

/// The `FROM` that begins a Dockerfile's first stage. Before it only
/// comments, blank lines and `ARG`s may stand (one of which may go on over
/// lines, by a backslash or the escape a directive names).
pub fn first_from(text: &str) -> Option<Range<usize>> {
    let mut escape = '\\';
    let mut directives = true;
    let mut goes_on = false;
    for (start, line) in lines(text) {
        let body = line.trim();
        if let Some(comment) = body.strip_prefix('#') {
            if let (true, Some((key, value))) = (directives, comment.split_once('=')) {
                if key.trim().eq_ignore_ascii_case("escape") {
                    escape = value.trim().chars().next().unwrap_or(escape);
                }
            }
            // A comment inside a line that goes on does not end it.
            continue;
        }
        directives = false;
        if body.is_empty() {
            continue;
        }
        let first = !goes_on;
        goes_on = body.ends_with(escape);
        if !first {
            continue;
        }
        let word = body.split_whitespace().next().unwrap_or_default();
        if word.eq_ignore_ascii_case("from") {
            let at = start + leading(line);
            return Some(at..at + 4);
        }
        if !word.eq_ignore_ascii_case("arg") {
            // Nothing Docker would build; nothing to start.
            return None;
        }
    }
    None
}

/// The file as a row names it: from the root with `/` where it is inside,
/// else whole.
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

/// A Dockerfile's run icon: Fleet's `docker-build` on its first `FROM`.
pub fn dockerfile_places(path: &Path, root: &Path, text: &str) -> Vec<Place> {
    let file = file_field(path, root);
    first_from(text)
        .map(|at| {
            let row = json!({
                "type": "docker-build",
                "name": format!("docker build {file}"),
                "file": file,
            });
            (at, row)
        })
        .into_iter()
        .collect()
}

/// A Compose file's `services` key and the names under it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Services {
    pub key: Option<Range<usize>>,
    pub names: Vec<(Range<usize>, String)>,
}

/// A line's key: its chars in the line, without its quotes, and its name.
fn key_of(line: &str) -> Option<(Range<usize>, String)> {
    let from = leading(line);
    let body = line.trim_start();
    let quote = body.chars().next().filter(|c| matches!(c, '"' | '\''));
    let (name, rest, at) = match quote {
        Some(q) => {
            let (name, rest) = body[1..].split_once(q)?;
            (name, rest, from + 1)
        }
        None => {
            // A colon ends a key only before a blank or the line's end.
            let end = body.match_indices(':').map(|(i, _)| i).find(|i| {
                let after = &body[i + 1..];
                after.is_empty() || after.starts_with([' ', '\t'])
            })?;
            (body[..end].trim_end(), &body[end..], from)
        }
    };
    rest.trim_start().strip_prefix(':')?;
    let special = quote.is_none() && name.starts_with(['#', '-', '?', '&', '*', '{', '[', '<']);
    if name.is_empty() || special {
        return None;
    }
    Some((at..at + name.chars().count(), name.to_string()))
}

/// The services of a Compose file written in YAML's block form, one name a
/// line; the flow form (`services: {web: …}`) gives none.
pub fn services(text: &str) -> Services {
    let mut out = Services::default();
    let mut inside = false;
    let mut indent = None;
    for (start, line) in lines(text) {
        let body = line.trim();
        if body.is_empty() || body.starts_with('#') {
            continue;
        }
        let depth = leading(line);
        if depth == 0 {
            if inside {
                break;
            }
            // A byte order mark is not part of the first key.
            let cut = line.trim_start_matches('\u{feff}');
            let mark = line.chars().count() - cut.chars().count();
            if let Some((at, name)) = key_of(cut) {
                if name == "services" {
                    inside = true;
                    let start = start + mark;
                    out.key = Some(start + at.start..start + at.end);
                }
            }
            continue;
        }
        if !inside {
            continue;
        }
        let depth_of_names = *indent.get_or_insert(depth);
        if depth == depth_of_names {
            if let Some((at, name)) = key_of(line) {
                out.names.push((start + at.start..start + at.end, name));
            }
        }
    }
    out
}

/// The files `docker compose` is given for the one at `path`: an override
/// file goes with the file it overrides, as Compose itself lays the two
/// together; any other stands alone.
fn compose_files(path: &Path, root: &Path) -> Vec<String> {
    let own = file_field(path, root);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    for end in [".override.yaml", ".override.yml"] {
        if let Some(stem) = name.strip_suffix(end) {
            let base = format!("{stem}{}", end.trim_start_matches(".override"));
            return vec![file_field(&path.with_file_name(base), root), own];
        }
    }
    vec![own]
}

/// A Compose file's run icons: Fleet's `docker-compose-up` for the whole
/// file on `services`, and for each service on its name.
pub fn compose_places(path: &Path, root: &Path, text: &str) -> Vec<Place> {
    let found = services(text);
    let files = compose_files(path, root);
    let own = file_field(path, root);
    let mut out = Vec::new();
    if let (Some(key), false) = (found.key, found.names.is_empty()) {
        out.push((
            key,
            json!({
                "type": "docker-compose-up",
                "name": format!("docker compose up {own}"),
                "files": files,
            }),
        ));
    }
    for (at, name) in found.names {
        out.push((
            at,
            json!({
                "type": "docker-compose-up",
                "name": format!("docker compose up {name}"),
                "files": files,
                "services": [name],
            }),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str, at: &Range<usize>) -> String {
        text.chars().skip(at.start).take(at.len()).collect()
    }

    #[test]
    fn the_first_from_is_found_past_what_may_stand_before_it() {
        let text = "# syntax=docker/dockerfile:1\n# é FROM x\n\nARG A=1 \\\n  # no\n  FROM=2\n  from alpine AS a\nFROM b\n";
        let at = first_from(text).unwrap();
        assert_eq!(cut(text, &at), "from");
        assert_eq!(
            first_from("# escape=`\r\nARG A=1 `\r\nFROM x\r\nFROM y\r\n").map(|r| r.start),
            Some("# escape=`\r\nARG A=1 `\r\nFROM x\r\n".len())
        );
        assert_eq!(first_from("RUN echo\nFROM x"), None);
        assert_eq!(first_from("FROMAGE x"), None);
        assert_eq!(first_from(""), None);
    }

    #[test]
    fn a_dockerfile_builds() {
        let root = Path::new("/w");
        let places = dockerfile_places(Path::new("/w/api/Dockerfile"), root, "FROM scratch\n");
        assert_eq!(places.len(), 1);
        assert_eq!(places[0].0, 0..4);
        assert_eq!(places[0].1["file"], "api/Dockerfile");
        assert_eq!(places[0].1["type"], "docker-build");
    }

    #[test]
    fn services_are_the_keys_one_step_under_services() {
        let text = "\u{feff}name: é\nx-common: &c\n  services:\n    no: 1\nservices: # all\n  # a comment\n\n  web:\n    image: a:b\n    command: |\n      db:\n      x\n  'db' :\n    ports:\n    - \"1:1\"\n  <<: *c\n  cache: {image: r}\nvolumes:\n  data:\n";
        let found = services(text);
        assert_eq!(cut(text, &found.key.unwrap()), "services");
        let names: Vec<_> = found.names.iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(names, ["web", "db", "cache"]);
        for (at, name) in &found.names {
            assert_eq!(&cut(text, at), name);
        }
        assert_eq!(services("services: {web: {image: a}}\n").names, []);
        // Half typed.
        assert_eq!(services("services:\n  we").names, []);
        assert_eq!(services("services:\r\n  web:\r\n").names[0].1, "web");
    }

    #[test]
    fn a_compose_file_starts_whole_or_by_service() {
        let root = Path::new("/w");
        let text = "services:\n  web:\n    image: a\n";
        let places = compose_places(Path::new("/w/compose.yaml"), root, text);
        assert_eq!(places.len(), 2);
        assert_eq!(places[0].1["files"], json!(["compose.yaml"]));
        assert_eq!(places[0].1.get("services"), None);
        assert_eq!(places[1].1["services"], json!(["web"]));
        let over = compose_places(Path::new("/w/d/docker-compose.override.yml"), root, text);
        assert_eq!(
            over[0].1["files"],
            json!(["d/docker-compose.yml", "d/docker-compose.override.yml"])
        );
        assert!(compose_places(Path::new("/w/compose.yaml"), root, "services:\n").is_empty());
    }
}
