//! Environments: `http-client.env.json` and `http-client.private.env.json`
//! beside a request file and in the folders above it, up to the
//! workspace's root.
//!
//! Each file is an object of environments, each an object of variables.
//! A nearer folder's value goes over a farther one's, and the private
//! file's over the public one's. The private file is only ever read: its
//! values are marked [`Value::secret`], never printed by `Debug`, and the
//! resolver hands them on as what must be masked wherever a request is
//! shown.
//!
//! What is read is bounded ([`EnvironmentFile`]): a regular file whose real
//! path, links followed, lies under the root, [`MAX_FILE`] bytes at most
//! and [`MAX_ALL`] for one request file's together; any other is a
//! [`Environments::problems`] row in words. A public file that is really a
//! private one (a link to it) keeps the private marking.

use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const PUBLIC: &str = "http-client.env.json";
pub const PRIVATE: &str = "http-client.private.env.json";

/// Whether `path` is the private environment file by its name.
pub fn is_private(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n == PRIVATE)
}

/// Whether `path` is one of the two environment files by its name.
pub fn is_environment_file(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n == PUBLIC || n == PRIVATE)
}

/// A variable's value and whether the private file gave it.
#[derive(Clone, PartialEq)]
pub struct Value {
    pub json: Json,
    pub secret: bool,
}

impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.secret {
            f.write_str("Value(secret)")
        } else {
            write!(f, "Value({})", self.json)
        }
    }
}

/// One environment's variables.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Variables(BTreeMap<String, Value>);

impl Variables {
    /// A variable by its name, or by a dotted path into an object
    /// (`client.host.url`); a whole name with dots in it is looked for
    /// first.
    pub fn get(&self, name: &str) -> Option<Value> {
        if let Some(v) = self.0.get(name) {
            return Some(v.clone());
        }
        let mut parts = name.split('.');
        let first = self.0.get(parts.next()?)?;
        let mut json = &first.json;
        for part in parts {
            json = match json {
                Json::Object(map) => map.get(part)?,
                Json::Array(list) => list.get(part.parse::<usize>().ok()?)?,
                _ => return None,
            };
        }
        Some(Value {
            json: json.clone(),
            secret: first.secret,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// For tests and callers that have values of their own.
    pub fn insert(&mut self, name: &str, json: Json, secret: bool) {
        self.0.insert(name.to_string(), Value { json, secret });
    }
}

/// The key of an environment's TLS block, as the JetBrains client names
/// it. WEEP reads one field of it, `verifyHostCertificate`, and only from
/// the private file.
pub const SSL: &str = "SSLConfiguration";

/// What an environment says of the server's certificate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostCheck {
    /// Checked: nothing says otherwise.
    Verify,
    /// The private file's `"verifyHostCertificate": false`.
    Skip,
    /// The public file asks to skip the check; it is not obeyed: a
    /// workspace's shared file must not turn the check off.
    PublicIgnored,
}

impl Variables {
    /// Whether this environment turns the certificate's check off, and
    /// whether it may.
    pub fn host_check(&self) -> HostCheck {
        let Some(block) = self.0.get(SSL) else {
            return HostCheck::Verify;
        };
        match (block.json.get("verifyHostCertificate"), block.secret) {
            (Some(Json::Bool(false)), true) => HostCheck::Skip,
            (Some(Json::Bool(false)), false) => HostCheck::PublicIgnored,
            _ => HostCheck::Verify,
        }
    }

    /// Whether the environment names a client certificate, which WEEP
    /// does not send.
    pub fn names_client_certificate(&self) -> bool {
        self.0
            .get(SSL)
            .is_some_and(|block| block.json.get("clientCertificate").is_some())
    }

    /// The variables' names, without the TLS block: for completion. Never
    /// a value.
    pub fn names(&self) -> Vec<&str> {
        self.0
            .keys()
            .map(String::as_str)
            .filter(|name| *name != SSL)
            .collect()
    }
}

/// A value as the text put into a request: a string as it is, anything
/// else as its JSON.
pub fn text_of(json: &Json) -> String {
    match json {
        Json::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The environments a request file may run with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Environments {
    /// In the files' order, the nearest folder's first.
    names: Vec<String>,
    by_name: BTreeMap<String, Variables>,
    /// A file that could not be read as environments: its path and why.
    /// Never a private file's text.
    pub problems: Vec<(PathBuf, String)>,
}

impl Environments {
    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn get(&self, name: &str) -> Option<&Variables> {
        self.by_name.get(name)
    }

    /// The environments of one file, in its order.
    fn add(&mut self, file: EnvironmentFile) -> Vec<String> {
        let map = match file.environments() {
            Ok(map) => map,
            Err(why) => {
                self.problems.push((file.path, why));
                return Vec::new();
            }
        };
        let mut names = Vec::new();
        for (name, variables) in map {
            let Json::Object(variables) = variables else {
                continue;
            };
            names.push(name.clone());
            let into = self.by_name.entry(name).or_default();
            for (key, json) in variables {
                let secret = file.private;
                into.0.insert(key, Value { json, secret });
            }
        }
        names
    }
}

/// The largest environment file read.
pub const MAX_FILE: u64 = 1024 * 1024;

/// The most read of all the environment files of one request file: the
/// environment's selector reads them on the main thread.
pub const MAX_ALL: u64 = 4 * 1024 * 1024;

/// An environment file that is there: its text, or why it is not read.
struct EnvironmentFile {
    path: PathBuf,
    /// The private file by its name, or a file that is really one.
    private: bool,
    text: Result<String, String>,
}

impl EnvironmentFile {
    /// The object of environments. serde_json's message names a line and
    /// a column, never the text.
    fn environments(&self) -> Result<serde_json::Map<String, Json>, String> {
        let text = self.text.as_ref().map_err(String::clone)?;
        match serde_json::from_str::<Json>(text) {
            Ok(Json::Object(map)) => Ok(map),
            Ok(_) => Err("not an object of environments".into()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// What tells one file on disk from another whatever path leads to it.
#[cfg(unix)]
type Identity = (u64, u64);
#[cfg(not(unix))]
type Identity = PathBuf;

/// The identity of the file `path` leads to, links followed.
fn identity(path: &Path) -> Option<Identity> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::metadata(path).ok()?;
        Some((meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    path.canonicalize().ok()
}

/// The reader of a request file's environment files: the one way to them.
struct Files {
    /// The farthest first.
    folders: Vec<PathBuf>,
    /// The folder every file must really lie in, links followed.
    within: PathBuf,
    /// What the private files' names lead to.
    privates: Vec<Identity>,
    /// Bytes still to be read.
    left: u64,
}

impl Files {
    fn of(file: &Path, root: &Path) -> Files {
        let folders = folders(file, root);
        // The root, or the file's own folder for one outside it.
        let within = match folders.first() {
            Some(first) if first.starts_with(root) => root,
            Some(first) => first,
            None => root,
        };
        Files {
            within: within
                .canonicalize()
                .unwrap_or_else(|_| within.to_path_buf()),
            privates: folders
                .iter()
                .filter_map(|folder| identity(&folder.join(PRIVATE)))
                .collect(),
            left: MAX_ALL,
            folders,
        }
    }

    /// The file `name` of `folder`; `None` where there is none.
    fn read(&mut self, folder: &Path, name: &str) -> Option<EnvironmentFile> {
        let path = folder.join(name);
        // The name itself, not what it links to: a link to nothing is said.
        std::fs::symlink_metadata(&path).ok()?;
        let real = path.canonicalize();
        let private = name == PRIVATE
            || real.as_deref().is_ok_and(is_private)
            || identity(&path).is_some_and(|id| self.privates.contains(&id));
        let text = real
            .map_err(|e| e.to_string())
            .and_then(|real| self.text(&real));
        Some(EnvironmentFile {
            path,
            private,
            text,
        })
    }

    /// The text of the file at the real path `real`, or why not.
    fn text(&mut self, real: &Path) -> Result<String, String> {
        use std::io::Read;
        if !real.starts_with(&self.within) {
            return Err("it is a link out of the workspace".into());
        }
        // Asked before the file is opened: opening a pipe waits.
        let meta = std::fs::metadata(real).map_err(|e| e.to_string())?;
        if !meta.is_file() {
            return Err("it is not a regular file".into());
        }
        let limit = MAX_FILE.min(self.left);
        let mut bytes = Vec::new();
        // The size is counted as it is read: a file may say another.
        std::fs::File::open(real)
            .and_then(|file| file.take(limit + 1).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_FILE {
            return Err("it is larger than 1 MiB".into());
        }
        if bytes.len() as u64 > limit {
            return Err("the environment files together are larger than 4 MiB".into());
        }
        self.left -= bytes.len() as u64;
        String::from_utf8(bytes).map_err(|_| "it is not UTF-8 text".into())
    }
}

/// The folders whose environment files count for `file`, the farthest
/// first: the workspace's root down to the file's own folder, or the
/// file's folder alone when it is outside the root.
fn folders(file: &Path, root: &Path) -> Vec<PathBuf> {
    let Some(own) = file.parent() else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = own
        .ancestors()
        .take_while(|a| a.starts_with(root))
        .map(Path::to_path_buf)
        .collect();
    if out.is_empty() {
        out.push(own.to_path_buf());
    }
    out.reverse();
    out
}

/// Where the environment files of the request file at `file` may lie, there
/// or not: what [`read`] looks for.
pub fn places(file: &Path, root: &Path) -> Vec<PathBuf> {
    folders(file, root)
        .iter()
        .flat_map(|folder| [folder.join(PUBLIC), folder.join(PRIVATE)])
        .collect()
}

/// Whether the file at the real path `real` is what the name of one of the
/// request file's private environment files leads to: that name may be a
/// link to a file of any other.
pub fn is_really_private(real: &Path, file: &Path, root: &Path) -> bool {
    identity(real).is_some_and(|id| Files::of(file, root).privates.contains(&id))
}

/// Where a variable of an environment is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declared {
    pub path: PathBuf,
    /// The private file: opened, its value never pointed at.
    pub private: bool,
    /// The chars of the variable's name in a public file's text.
    pub name: Option<std::ops::Range<usize>>,
}

/// The chars of key `name` (without its quotes) inside the object of
/// `environment` in an environment file's text. A small reader of JSON's
/// strings and braces: serde gives no places.
fn key_range(text: &str, environment: &str, name: &str) -> Option<std::ops::Range<usize>> {
    let chars: Vec<char> = text.chars().collect();
    let mut depth = 0usize;
    let mut in_environment = false;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '{' | '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            '"' => {
                let start = i + 1;
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    if chars[i] == '\\' {
                        i += 1;
                    }
                    i += 1;
                }
                let end = i.min(chars.len());
                let mut after = end + 1;
                while chars.get(after).is_some_and(|c| c.is_whitespace()) {
                    after += 1;
                }
                if chars.get(after) == Some(&':') {
                    let key: String = chars[start..end].iter().collect();
                    match depth {
                        1 => in_environment = key == environment,
                        2 if in_environment && key == name => return Some(start..end),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Where variable `name` of `environment` comes from for the request
/// file at `file`: the file whose value a request gets (the private ones
/// first, a nearer folder's before a farther one's). A dotted name is
/// found by its first part.
pub fn declared(file: &Path, root: &Path, environment: &str, name: &str) -> Option<Declared> {
    let mut files = Files::of(file, root);
    let folders = files.folders.clone();
    for file_name in [PRIVATE, PUBLIC] {
        for folder in folders.iter().rev() {
            let Some(found) = files.read(folder, file_name) else {
                continue;
            };
            let Ok(text) = &found.text else {
                continue;
            };
            let Ok(json) = serde_json::from_str::<Json>(text) else {
                continue;
            };
            let Some(variables) = json.get(environment).and_then(Json::as_object) else {
                continue;
            };
            let key = if variables.contains_key(name) {
                name
            } else {
                name.split('.').next().unwrap_or(name)
            };
            if !variables.contains_key(key) {
                continue;
            }
            return Some(Declared {
                name: (!found.private)
                    .then(|| key_range(text, environment, key))
                    .flatten(),
                private: found.private,
                path: found.path,
            });
        }
    }
    None
}

/// Reads the environments of the request file at `file` in the workspace
/// at `root`. Reads files only; a missing one is no problem, one that is
/// not read (a link out of the workspace, no regular file, too large) is.
pub fn read(file: &Path, root: &Path) -> Environments {
    let mut files = Files::of(file, root);
    let folders = files.folders.clone();
    let mut all = Environments::default();
    // Public files first, the farthest first, then the private ones over
    // them.
    let mut names: Vec<(usize, Vec<String>)> = Vec::new();
    for file_name in [PUBLIC, PRIVATE] {
        for (depth, folder) in folders.iter().enumerate() {
            if let Some(found) = files.read(folder, file_name) {
                names.push((depth, all.add(found)));
            }
        }
    }
    // The names: the nearest folder's first, its public file's before its
    // private one's.
    names.sort_by_key(|(depth, _)| std::cmp::Reverse(*depth));
    let mut seen = std::collections::HashSet::new();
    all.names = names
        .into_iter()
        .flat_map(|(_, names)| names)
        .filter(|name| seen.insert(name.clone()))
        .collect();
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nearer_goes_over_farther_and_private_over_public() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let service = root.join("service1");
        std::fs::create_dir_all(&service).unwrap();
        std::fs::write(
            root.join(PUBLIC),
            r#"{"dev": {"host": "root.test", "port": 80, "client": {"host": {"url": "c.test"}}}, "prod": {"host": "p.test"}}"#,
        )
        .unwrap();
        std::fs::write(
            service.join(PUBLIC),
            r#"{"dev": {"host": "service.test", "key": "public"}}"#,
        )
        .unwrap();
        std::fs::write(
            service.join(PRIVATE),
            r#"{"dev": {"key": "s3cret"}, "local": {"host": "127.0.0.1"}}"#,
        )
        .unwrap();
        let all = read(&service.join("a.http"), root);
        assert_eq!(all.names(), ["dev", "local", "prod"]);
        let dev = all.get("dev").unwrap();
        assert_eq!(dev.get("host").unwrap().json, json!("service.test"));
        assert!(!dev.get("host").unwrap().secret);
        assert_eq!(text_of(&dev.get("port").unwrap().json), "80");
        let key = dev.get("key").unwrap();
        assert_eq!(key.json, json!("s3cret"));
        assert!(key.secret);
        assert_eq!(dev.get("client.host.url").unwrap().json, json!("c.test"));
        assert!(dev.get("client.nothing").is_none());
        assert!(all.get("nowhere").is_none());
        // A file in the root sees the root's files alone.
        let all = read(&root.join("b.http"), root);
        assert_eq!(all.names(), ["dev", "prod"]);
        assert_eq!(
            all.get("dev").unwrap().get("host").unwrap().json,
            json!("root.test")
        );
    }

    #[test]
    fn a_secret_is_never_printed_and_a_bad_file_is_said_without_its_text() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(PRIVATE), r#"{"dev": {"key": "s3cret"}"#).unwrap();
        std::fs::write(dir.path().join(PUBLIC), r#"{"dev": {"key": "shown"}}"#).unwrap();
        let all = read(&dir.path().join("a.http"), dir.path());
        assert_eq!(all.problems.len(), 1);
        assert!(!format!("{all:?}").contains("s3cret"));
        std::fs::write(dir.path().join(PRIVATE), r#"{"dev": {"key": "s3cret"}}"#).unwrap();
        let all = read(&dir.path().join("a.http"), dir.path());
        assert!(all.problems.is_empty());
        let shown = format!("{all:?}");
        assert!(!shown.contains("s3cret"), "{shown}");
        assert!(shown.contains("secret"));
        assert!(is_private(&dir.path().join(PRIVATE)));
        assert!(is_environment_file(&dir.path().join(PUBLIC)));
        assert!(!is_environment_file(&dir.path().join("a.http")));
    }

    #[test]
    fn only_the_private_file_turns_the_certificates_check_off() {
        let dir = tempfile::tempdir().unwrap();
        let off = r#"{"SSLConfiguration": {"verifyHostCertificate": false}, "host": "h"}"#;
        std::fs::write(
            dir.path().join(PUBLIC),
            format!(r#"{{"shared": {off}, "both": {off}, "plain": {{"host": "h"}}}}"#),
        )
        .unwrap();
        std::fs::write(
            dir.path().join(PRIVATE),
            format!(
                r#"{{"mine": {off}, "both": {{"SSLConfiguration": {{"verifyHostCertificate": true, "clientCertificate": "c.pem"}}}}}}"#
            ),
        )
        .unwrap();
        let all = read(&dir.path().join("a.http"), dir.path());
        assert_eq!(all.get("mine").unwrap().host_check(), HostCheck::Skip);
        assert_eq!(
            all.get("shared").unwrap().host_check(),
            HostCheck::PublicIgnored
        );
        // The private file's block goes over the public one's, whole.
        assert_eq!(all.get("both").unwrap().host_check(), HostCheck::Verify);
        assert!(all.get("both").unwrap().names_client_certificate());
        assert_eq!(all.get("plain").unwrap().host_check(), HostCheck::Verify);
        assert_eq!(all.get("mine").unwrap().names(), ["host"]);

        // However near the public file: a nested one over a farther private
        // file's block is not obeyed, and changes nothing there.
        let api = dir.path().join("api");
        std::fs::create_dir_all(&api).unwrap();
        std::fs::write(
            api.join(PUBLIC),
            format!(r#"{{"both": {off}, "new": {off}}}"#),
        )
        .unwrap();
        let all = read(&api.join("a.http"), dir.path());
        assert_eq!(all.get("both").unwrap().host_check(), HostCheck::Verify);
        assert_eq!(
            all.get("new").unwrap().host_check(),
            HostCheck::PublicIgnored
        );
        // Only the word `false` turns it off.
        std::fs::write(
            api.join(PRIVATE),
            r#"{"text": {"SSLConfiguration": {"verifyHostCertificate": "false"}}, "null": {"SSLConfiguration": null}, "top": {"verifyHostCertificate": false}}"#,
        )
        .unwrap();
        let all = read(&api.join("a.http"), dir.path());
        for name in ["text", "null", "top"] {
            assert_eq!(all.get(name).unwrap().host_check(), HostCheck::Verify);
        }
    }

    #[test]
    fn a_variable_is_found_where_its_value_comes_from() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let api = root.join("api");
        std::fs::create_dir_all(&api).unwrap();
        let public = "{\n  \"prod\": {\"host\": \"p\"},\n  \"dev\": {\n    \"a\\\"b\": 1,\n    \"host\": \"h\",\n    \"client\": {\"host\": \"c\"}\n  }\n}\n";
        std::fs::write(root.join(PUBLIC), public).unwrap();
        std::fs::write(api.join(PUBLIC), r#"{"dev": {"port": 1}}"#).unwrap();
        std::fs::write(root.join(PRIVATE), r#"{"dev": {"token": "s3cret"}}"#).unwrap();
        let file = api.join("a.http");
        let host = declared(&file, root, "dev", "host").unwrap();
        assert_eq!(host.path, root.join(PUBLIC));
        assert!(!host.private);
        let at = host.name.unwrap();
        let found: String = public.chars().skip(at.start).take(at.len()).collect();
        assert_eq!(found, "host");
        // The one in `dev`, not `prod`'s, nor the one a level deeper.
        assert_eq!(
            public.chars().take(at.start).filter(|c| *c == '\n').count(),
            4
        );
        assert_eq!(
            declared(&file, root, "dev", "client.host").unwrap().name,
            key_range(public, "dev", "client")
        );
        assert_eq!(
            declared(&file, root, "dev", "port").unwrap().path,
            api.join(PUBLIC)
        );
        // The private file's: its path, no place in it.
        let token = declared(&file, root, "dev", "token").unwrap();
        assert_eq!(token.path, root.join(PRIVATE));
        assert!(token.private && token.name.is_none());
        assert!(declared(&file, root, "dev", "nothing").is_none());
        assert!(declared(&file, root, "prod", "port").is_none());
    }

    #[test]
    fn the_places_are_the_two_files_of_each_folder_up_to_the_root() {
        let places = |file: &str| places(Path::new(file), Path::new("/w"));
        let paths = |list: &[&str]| list.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(
            places("/w/a/r.http"),
            paths(&[
                "/w/http-client.env.json",
                "/w/http-client.private.env.json",
                "/w/a/http-client.env.json",
                "/w/a/http-client.private.env.json",
            ])
        );
        assert_eq!(places("/x/r.http").len(), 2);
    }

    #[test]
    fn a_file_outside_the_root_reads_its_own_folder() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        std::fs::write(other.path().join(PUBLIC), r#"{"x": {"a": 1}}"#).unwrap();
        let all = read(&other.path().join("a.http"), root.path());
        assert_eq!(all.names(), ["x"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_a_device_a_pipe_and_a_large_file_are_refused_in_words() {
        use std::os::unix::fs::symlink;
        let outer = tempfile::tempdir().unwrap();
        let root = outer.path().join("w");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(outer.path().join("out.json"), r#"{"dev": {"a": "OUT"}}"#).unwrap();
        let file = root.join("a.http");
        let public = root.join(PUBLIC);
        let refused = |words: &str| {
            let all = read(&file, &root);
            assert_eq!(all.names().len(), 0, "{words}");
            assert_eq!(all.problems.len(), 1, "{words}");
            assert_eq!(all.problems[0].0, public);
            assert!(all.problems[0].1.contains(words), "{:?}", all.problems);
            assert!(declared(&file, &root, "dev", "a").is_none());
        };
        symlink(outer.path().join("out.json"), &public).unwrap();
        refused("a link out of the workspace");
        std::fs::remove_file(&public).unwrap();
        symlink("/dev/zero", &public).unwrap();
        refused("a link out of the workspace");
        std::fs::remove_file(&public).unwrap();
        // A pipe nobody writes to: reading it would wait for ever.
        let made = std::process::Command::new("mkfifo").arg(&public).status();
        if made.is_ok_and(|s| s.success()) {
            refused("not a regular file");
            std::fs::remove_file(&public).unwrap();
        }
        let large = format!(r#"{{"dev": {{"a": "{}"}}}}"#, "x".repeat(MAX_FILE as usize));
        std::fs::write(&public, large).unwrap();
        refused("larger than 1 MiB");
        std::fs::remove_file(&public).unwrap();
        std::fs::create_dir(&public).unwrap();
        refused("not a regular file");
        std::fs::remove_dir(&public).unwrap();
        // A link that stays inside is read.
        std::fs::write(root.join("shared.json"), r#"{"dev": {"a": "in"}}"#).unwrap();
        symlink(root.join("shared.json"), &public).unwrap();
        let all = read(&file, &root);
        assert!(all.problems.is_empty());
        assert_eq!(all.get("dev").unwrap().get("a").unwrap().json, json!("in"));
        // So is a workspace that is itself reached through a link.
        let link = outer.path().join("link");
        symlink(&root, &link).unwrap();
        assert_eq!(read(&link.join("a.http"), &link).names(), ["dev"]);
    }

    #[test]
    fn all_the_files_of_a_request_together_are_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let mut folder = dir.path().to_path_buf();
        for n in 0..8 {
            folder = folder.join(format!("d{n}"));
            std::fs::create_dir(&folder).unwrap();
            let text = format!(r#"{{"e{n}": {{"a": "{}"}}}}"#, "x".repeat(1_000_000));
            std::fs::write(folder.join(PUBLIC), text).unwrap();
        }
        let all = read(&folder.join("a.http"), dir.path());
        assert_eq!(all.names(), ["e3", "e2", "e1", "e0"]);
        assert_eq!(all.problems.len(), 4);
        assert!(all.problems[0].1.contains("together are larger than 4 MiB"));
    }

    #[cfg(unix)]
    #[test]
    fn a_public_file_that_is_really_a_private_one_stays_private() {
        use std::os::unix::fs::symlink;
        let secret = r#"{"dev": {"token": "s3cret"}}"#;
        let check = |root: &Path| {
            let file = root.join("a.http");
            let all = read(&file, root);
            let token = all.get("dev").unwrap().get("token").unwrap();
            assert!(token.secret);
            assert!(!format!("{all:?}").contains("s3cret"));
            let place = declared(&file, root, "dev", "token").unwrap();
            assert!(place.private && place.name.is_none());
        };
        // A link to a file of the private name, wherever in the workspace.
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("other");
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join(PRIVATE), secret).unwrap();
        symlink(other.join(PRIVATE), dir.path().join(PUBLIC)).unwrap();
        check(dir.path());
        // Both names lead to one file of another name; a hard link.
        for hard in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let kept = dir.path().join("kept.json");
            std::fs::write(&kept, secret).unwrap();
            for name in [PUBLIC, PRIVATE] {
                if hard {
                    std::fs::hard_link(&kept, dir.path().join(name)).unwrap();
                } else {
                    symlink(&kept, dir.path().join(name)).unwrap();
                }
            }
            // The public one's value alone, as a nearer one would give it.
            let mut files = Files::of(&dir.path().join("a.http"), dir.path());
            assert!(files.read(dir.path(), PUBLIC).unwrap().private);
            check(dir.path());
        }
    }
}
