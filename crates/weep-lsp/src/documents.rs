//! Documents a server hands out that the user did not write (the C# and
//! F# pack's rung 1): a decompiled type, a source generator's output.
//! WEEP shows each read-only.
//!
//! Two forms: a URI of the server's own scheme whose text a request gives
//! (`weep_lang::Documents`: csharp-ls' `csharp:` and `csharp/metadata`,
//! roslyn-ls' `roslyn-source-generated:` and LSP 3.18's
//! `workspace/textDocumentContent`), kept
//! as a file in WEEP's cache ([`cache_path`]) made read-only on disk; and
//! a real file the server wrote into the temporary folder (roslyn-ls'
//! decompiled sources, `MetadataAsSource/...`), which [`handed_out`] tells.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The row's entry for `uri`'s scheme, if the server hands out such
/// documents.
pub fn of<'a>(
    documents: &'a [weep_lang::Documents],
    uri: &str,
) -> Option<&'a weep_lang::Documents> {
    let scheme = uri.split_once(':')?.0;
    documents.iter().find(|d| d.scheme == scheme)
}

/// What the request for the text is sent: the URI at the row's place.
pub fn params(documents: &weep_lang::Documents, uri: &str) -> Value {
    documents
        .uri_at
        .rsplit('.')
        .fold(json!(uri), |inner, key| json!({ key: inner }))
}

/// The text in the request's answer.
pub fn text(documents: &weep_lang::Documents, answer: &Value) -> Option<String> {
    answer.get(documents.text)?.as_str().map(str::to_string)
}

/// Where the text of `uri` is kept, under `cache` (WEEP's folder for
/// them), in a folder per server row: the URI's path made safe as names,
/// its last part the file's name (so the file's language is its own).
pub fn cache_path(cache: &Path, row: &str, uri: &str) -> PathBuf {
    let rest = uri.split_once(':').map_or(uri, |(_, r)| r);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let mut path = cache.join(safe(row));
    for part in rest
        .split('/')
        .filter(|p| !p.is_empty() && *p != "." && *p != "..")
    {
        path.push(safe(&percent_decoded(part)));
    }
    path
}

/// A name made of what is safe in a file name on every system.
fn safe(part: &str) -> String {
    part.chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect()
}

fn percent_decoded(part: &str) -> String {
    let bytes = part.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(a), Some(b)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((a * 16 + b) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Writes a document's text where [`cache_path`] keeps it and makes the
/// file read-only (one there from before is replaced).
pub fn keep(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if let Ok(meta) = std::fs::metadata(path) {
        let mut writable = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        writable.set_readonly(false);
        std::fs::set_permissions(path, writable)?;
    }
    std::fs::write(path, text)?;
    let mut permissions = std::fs::metadata(path)?.permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(path, permissions)
}

/// Whether a file a server named as a place (a declaration's) is one it
/// wrote itself for the user to read: in the temporary folder (`temp`,
/// the server's own or the system's), outside the workspace (`root`).
pub fn handed_out(path: &Path, root: &Path, temp: &Path) -> bool {
    !path.starts_with(root) && path.starts_with(temp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roslyn() -> &'static weep_lang::Server {
        weep_lang::server("roslyn").unwrap()
    }

    #[test]
    fn a_scheme_names_its_request() {
        let csharp = of(
            roslyn().documents,
            "csharp:/w/App/App.csproj/decompiled/System.Console.cs",
        )
        .unwrap();
        assert_eq!(csharp.request, "csharp/metadata");
        assert_eq!(
            text(csharp, &json!({"source": "class Console {}"})).as_deref(),
            Some("class Console {}")
        );
        let generated = of(
            roslyn().documents,
            "roslyn-source-generated://x/RegexGenerator.g.cs?assemblyName=a",
        )
        .unwrap();
        assert_eq!(generated.text, "text");
        assert!(of(roslyn().documents, "file:///w/a.cs").is_none());
        assert_eq!(
            params(csharp, "csharp:/a.cs"),
            json!({"textDocument": {"uri": "csharp:/a.cs"}})
        );
        assert_eq!(
            params(generated, "roslyn-source-generated://x/A.g.cs"),
            json!({"uri": "roslyn-source-generated://x/A.g.cs"})
        );
    }

    #[test]
    fn a_document_is_kept_under_its_rows_folder_by_its_name() {
        let cache = Path::new("/c");
        let path = cache_path(
            cache,
            "roslyn",
            "csharp:/w/App/App.csproj/decompiled/System.Console.cs",
        );
        assert_eq!(
            path,
            Path::new("/c/roslyn/w/App/App.csproj/decompiled/System.Console.cs")
        );
        let path = cache_path(
            cache,
            "roslyn",
            "roslyn-source-generated://p/../Gen%20Out.g.cs?id=1",
        );
        assert_eq!(path, Path::new("/c/roslyn/p/Gen Out.g.cs"));
    }

    #[test]
    fn a_kept_document_is_read_only_and_can_be_kept_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a").join("B.cs");
        keep(&path, "one").unwrap();
        assert!(std::fs::metadata(&path).unwrap().permissions().readonly());
        keep(&path, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        assert!(std::fs::metadata(&path).unwrap().permissions().readonly());
    }

    #[test]
    fn a_servers_temporary_file_outside_the_workspace_is_handed_out() {
        let temp = Path::new("/tmp");
        assert!(handed_out(
            Path::new("/tmp/MetadataAsSource/1/Console.cs"),
            Path::new("/home/u/w"),
            temp
        ));
        assert!(!handed_out(
            Path::new("/home/u/w/Program.cs"),
            Path::new("/home/u/w"),
            temp
        ));
        // A workspace in the temporary folder: its own files are its own.
        assert!(!handed_out(
            Path::new("/tmp/w/Program.cs"),
            Path::new("/tmp/w"),
            temp
        ));
    }
}
