//! `file:` URIs and paths, both ways, as plain text. lsp-types 0.97's `Uri`
//! is a parsed RFC 3986 string with no file path conversions (0.95's
//! `url::Url` had them), so WEEP writes its own here. The platform is a
//! parameter, not a `cfg`, so Windows' forms are tested on any machine;
//! [`Platform::HOST`] is the one WEEP runs on.
//!
//! What a URI is written as follows the `url` crate's `from_file_path`, which
//! rust-analyzer answers with, so the URIs a server echoes are the ones sent:
//! a byte outside RFC 3986's path characters percent-encoded with upper case
//! hex, a Windows drive's letter in lower case as VS Code writes it
//! (`file:///c:/…`), a UNC path's server as the host. What a URI is read as
//! takes every spelling servers send: a drive's letter in either case, its
//! colon as `:`, `%3A`, `%3a` or `|`, an empty or `localhost` host, a UNC
//! path as a host or as `file:////server/share`, any hex case, a query or
//! fragment left off.

/// Whose paths: Unix's (`/a/b`) or Windows' (`C:\a\b`, `\\server\share\a`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Unix,
    Windows,
}

impl Platform {
    /// The platform WEEP was built for.
    pub const HOST: Platform = if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Unix
    };
}

/// The `file:` URI of an absolute path, `None` for a relative one or a
/// Windows path with no URI form (a device path such as `\\.\pipe\x`, a
/// drive-relative `C:a`).
pub fn from_path(path: &str, platform: Platform) -> Option<String> {
    match platform {
        Platform::Unix => from_unix_path(path),
        Platform::Windows => from_windows_path(path),
    }
}

/// The path a `file:` URI names, `None` for another scheme, for a URI that
/// does not name a path on `platform` (a host other than `localhost` on
/// Unix, no drive or server on Windows), or for one whose decoded bytes are
/// no UTF-8 or put a separator or a NUL inside a name.
pub fn to_path(uri: &str, platform: Platform) -> Option<String> {
    let rest = strip_scheme(uri)?;
    // The query and fragment name no part of the file.
    let rest = &rest[..rest.find(['?', '#']).unwrap_or(rest.len())];
    let (host, path) = match rest.strip_prefix("//") {
        Some(after) => {
            let end = after.find('/').unwrap_or(after.len());
            (&after[..end], &after[end..])
        }
        None => ("", rest),
    };
    let host = if host.eq_ignore_ascii_case("localhost") {
        ""
    } else {
        host
    };
    if !path.is_empty() && !path.starts_with('/') {
        return None;
    }
    match platform {
        Platform::Unix => {
            if !host.is_empty() {
                return None;
            }
            let mut out = String::new();
            for segment in path.split('/').skip(1) {
                out.push('/');
                out.push_str(&decode_name(segment, &['/'])?);
            }
            Some(if out.is_empty() { "/".into() } else { out })
        }
        Platform::Windows => to_windows_path(host, path),
    }
}

/// A `file:` URI a server sent that RFC 3986 refuses, made one it takes by
/// percent-encoding what it may not hold raw: rust-analyzer writes a
/// path's `[`, `]` and `|` as they are (the `url` crate does), and an
/// answer with one would not parse into lsp-types' `Uri`. A raw `\` is a
/// `/`, as the `url` crate read it (the WHATWG URL standard's rule for
/// `file:`). `None` when the text is no `file:` URI or needs nothing.
pub fn repair(uri: &str) -> Option<String> {
    strip_scheme(uri)?;
    let bytes = uri.as_bytes();
    let mut out = String::with_capacity(uri.len() + 8);
    let mut changed = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let escape = b == b'%'
            && bytes
                .get(i + 1..i + 3)
                .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit));
        if escape || allowed(b) || b"?#".contains(&b) {
            out.push(b as char);
        } else if b == b'\\' {
            out.push('/');
            changed = true;
        } else {
            push_escaped(&mut out, b);
            changed = true;
        }
        i += 1;
    }
    changed.then_some(out)
}

/// The text after `file:`, whatever the scheme's case.
fn strip_scheme(uri: &str) -> Option<&str> {
    let scheme = uri.get(..5)?;
    scheme.eq_ignore_ascii_case("file:").then(|| &uri[5..])
}

/// RFC 3986's `pchar` less `%`: what a path segment holds unescaped.
fn allowed(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&b)
}

fn push_escaped(out: &mut String, b: u8) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    out.push('%');
    out.push(HEX[(b >> 4) as usize] as char);
    out.push(HEX[(b & 15) as usize] as char);
}

/// One path name percent-encoded for a URI's path.
fn encode_name(name: &str, out: &mut String) {
    for &b in name.as_bytes() {
        if allowed(b) && b != b'/' {
            out.push(b as char);
        } else {
            push_escaped(out, b);
        }
    }
}

/// One segment of a URI's path decoded, `None` when the bytes are no UTF-8
/// or hold a NUL or one of `separators`.
fn decode_name(segment: &str, separators: &[char]) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        let escaped = (bytes[i] == b'%')
            .then(|| Some((hex(*bytes.get(i + 1)?)? << 4 | hex(*bytes.get(i + 2)?)?) as u8))
            .flatten();
        match escaped {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    let name = String::from_utf8(out).ok()?;
    (!name.contains('\0') && !name.contains(separators)).then_some(name)
}

fn from_unix_path(path: &str) -> Option<String> {
    if !path.starts_with('/') {
        return None;
    }
    let mut out = String::from("file://");
    // As `Path::components` reads it: no empty or `.` names.
    for name in path.split('/').filter(|n| !n.is_empty() && *n != ".") {
        out.push('/');
        encode_name(name, &mut out);
    }
    if out.len() == "file://".len() {
        out.push('/');
    }
    Some(out)
}

fn from_windows_path(path: &str) -> Option<String> {
    // A verbatim path (`\\?\`) takes only `\` as a separator.
    let (verbatim, rest) = match path.strip_prefix(r"\\?\") {
        Some(rest) => (true, rest),
        None => (false, path),
    };
    let is_separator = |c: char| c == '\\' || (!verbatim && c == '/');
    let mut out = String::from("file://");
    let names: &str;
    let unc = if verbatim {
        rest.get(..4)
            .filter(|p| p.eq_ignore_ascii_case(r"UNC\"))
            .map(|_| &rest[4..])
    } else {
        rest.strip_prefix(['\\', '/'])
            .and_then(|r| r.strip_prefix(['\\', '/']))
    };
    if let Some(unc) = unc {
        // `\\server\share\…`: the server is the host, the share the first name.
        let (server, after) = unc.split_once(is_separator)?;
        let (share, after) = after.split_once(is_separator).unwrap_or((after, ""));
        if server.is_empty() || share.is_empty() || server == "." || server == "?" {
            return None;
        }
        for &b in server.to_ascii_lowercase().as_bytes() {
            if b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=".contains(&b) {
                out.push(b as char);
            } else {
                push_escaped(&mut out, b);
            }
        }
        out.push('/');
        encode_name(share, &mut out);
        names = after;
    } else {
        let bytes = rest.as_bytes();
        let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
        if !drive || !rest[2..].starts_with(is_separator) {
            return None;
        }
        out.push('/');
        out.push(bytes[0].to_ascii_lowercase() as char);
        out.push(':');
        names = &rest[2..];
    }
    let mut any = false;
    for name in names
        .split(is_separator)
        .filter(|n| !n.is_empty() && (verbatim || *n != "."))
    {
        out.push('/');
        encode_name(name, &mut out);
        any = true;
    }
    if !any && unc.is_none() {
        out.push('/');
    }
    Some(out)
}

fn to_windows_path(host: &str, path: &str) -> Option<String> {
    let mut segments = path.split('/').skip(1).peekable();
    let mut out = String::new();
    // `file:////server/share/…`: a UNC path written in the path.
    let (host, mut segments) = if host.is_empty() && path.starts_with("//") {
        segments.next();
        let server = segments.next().filter(|s| !s.is_empty())?;
        (server, segments)
    } else {
        (host, segments)
    };
    if !host.is_empty() {
        out.push_str(r"\\");
        out.push_str(&decode_name(host, &['/', '\\'])?);
        // The share.
        let share = segments.next().filter(|s| !s.is_empty())?;
        out.push('\\');
        out.push_str(&decode_name(share, &['/', '\\'])?);
    } else {
        let first = segments.next()?;
        let drive = decode_name(first, &['/', '\\'])?;
        let drive = drive.replace('|', ":");
        let bytes = drive.as_bytes();
        if bytes.len() != 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
            return None;
        }
        out.push(bytes[0].to_ascii_uppercase() as char);
        out.push(':');
        if segments.peek().is_none() {
            out.push('\\');
        }
    }
    for segment in segments {
        out.push('\\');
        out.push_str(&decode_name(segment, &['/', '\\'])?);
    }
    Some(out)
}

/// A Windows drive's URI as WEEP writes it (`file:///c:/…`, [`from_path`])
/// when a server spelled the drive otherwise: its letter in upper case, its
/// colon as `%3A`, `%3a` or `|` (VS Code's own form is `file:///c%3A/…`,
/// which vtsls and the other Node.js servers answer with). The rest is
/// left as it is. `None` when the URI names no drive or is in that form
/// already. Read on Windows alone: elsewhere `/C:` is a folder's name.
pub fn drive_form(uri: &str) -> Option<String> {
    let rest = strip_scheme(uri)?;
    let path = rest.strip_prefix("///").or_else(|| {
        let after = rest.strip_prefix("//")?;
        let (host, path) = after.split_at(after.find('/')?);
        host.eq_ignore_ascii_case("localhost")
            .then(|| path.strip_prefix('/'))
            .flatten()
    })?;
    let letter = path.chars().next().filter(char::is_ascii_alphabetic)?;
    let after = &path[1..];
    let tail = [":", "%3A", "%3a", "|"]
        .iter()
        .find_map(|colon| after.strip_prefix(colon))?;
    if !(tail.is_empty() || tail.starts_with('/')) {
        return None;
    }
    let mended = format!("file:///{}:{tail}", letter.to_ascii_lowercase());
    (mended != uri).then_some(mended)
}

/// Every URI a server's message holds, mended by [`repair`] where RFC 3986
/// refuses it: the values of the protocol's URI fields and the keys of its
/// maps by URI (a workspace edit's `changes`, a diagnostic report's
/// `relatedDocuments`). Nothing else is touched, so text that merely
/// starts with `file:` (a completion's insert text) stays as it is. On
/// Windows a drive's URI is also put in WEEP's form ([`drive_form`]), so a
/// URI a server answers with compares equal to the one WEEP sent.
pub fn repair_json(value: &mut serde_json::Value) {
    repair_json_on(value, Platform::HOST);
}

/// [`repair_json`] as on `platform`.
pub fn repair_json_on(value: &mut serde_json::Value, platform: Platform) {
    let mend = |s: &str| -> Option<String> {
        let repaired = repair(s);
        let now = repaired.as_deref().unwrap_or(s);
        match platform {
            Platform::Windows => drive_form(now).or(repaired),
            Platform::Unix => repaired,
        }
    };
    repair_with(value, &mend);
}

fn repair_with(value: &mut serde_json::Value, mend: &dyn Fn(&str) -> Option<String>) {
    use serde_json::Value;
    const FIELDS: &[&str] = &[
        "uri",
        "targetUri",
        "oldUri",
        "newUri",
        "baseUri",
        "scopeUri",
        "rootUri",
        "target",
        "href",
    ];
    const MAPS: &[&str] = &["changes", "relatedDocuments"];
    match value {
        Value::Array(items) => items.iter_mut().for_each(|i| repair_with(i, mend)),
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                match item {
                    Value::String(s) if FIELDS.contains(&key.as_str()) => {
                        if let Some(mended) = mend(s) {
                            *s = mended;
                        }
                    }
                    Value::Object(inner) if MAPS.contains(&key.as_str()) => {
                        if inner.keys().any(|k| mend(k).is_some()) {
                            *inner = std::mem::take(inner)
                                .into_iter()
                                .map(|(k, v)| (mend(&k).unwrap_or(k), v))
                                .collect();
                        }
                        inner.values_mut().for_each(|i| repair_with(i, mend));
                    }
                    _ => repair_with(item, mend),
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::Platform::{Unix, Windows};
    use super::*;

    #[test]
    fn paths_as_uris() {
        let table: &[(Platform, &str, Option<&str>)] = &[
            // Unix.
            (Unix, "/home/me/a.rs", Some("file:///home/me/a.rs")),
            (Unix, "/", Some("file:///")),
            (Unix, "/a//b/./c/", Some("file:///a/b/c")),
            (Unix, "/a/../b", Some("file:///a/../b")),
            (Unix, "/my dir/a b.rs", Some("file:///my%20dir/a%20b.rs")),
            (
                Unix,
                "/tmp/naïve/日本.rs",
                Some("file:///tmp/na%C3%AFve/%E6%97%A5%E6%9C%AC.rs"),
            ),
            (
                Unix,
                "/w/[id]/page.tsx",
                Some("file:///w/%5Bid%5D/page.tsx"),
            ),
            (Unix, "/w/100%/a#b?c", Some("file:///w/100%25/a%23b%3Fc")),
            (
                Unix,
                "/w/a:b@c+d,e;f=g(h)!$&'*~",
                Some("file:///w/a:b@c+d,e;f=g(h)!$&'*~"),
            ),
            (
                Unix,
                r"/w/back\slash|{}^`",
                Some("file:///w/back%5Cslash%7C%7B%7D%5E%60"),
            ),
            (Unix, "relative/a.rs", None),
            (Unix, "", None),
            // Windows drives, the letter written in lower case.
            (
                Windows,
                r"C:\Users\me\a.rs",
                Some("file:///c:/Users/me/a.rs"),
            ),
            (
                Windows,
                r"c:\Users\me\a.rs",
                Some("file:///c:/Users/me/a.rs"),
            ),
            (
                Windows,
                "D:/mixed/slashes\\a.rs",
                Some("file:///d:/mixed/slashes/a.rs"),
            ),
            (Windows, r"C:\", Some("file:///c:/")),
            (
                Windows,
                r"C:\My Files\naïve.rs",
                Some("file:///c:/My%20Files/na%C3%AFve.rs"),
            ),
            (Windows, r"C:\a\.\b\\c", Some("file:///c:/a/b/c")),
            (Windows, r"\\?\C:\long\a.rs", Some("file:///c:/long/a.rs")),
            // UNC paths: the server is the host.
            (
                Windows,
                r"\\Server\share\dir\a.rs",
                Some("file://server/share/dir/a.rs"),
            ),
            (
                Windows,
                r"\\server\my share\a b.rs",
                Some("file://server/my%20share/a%20b.rs"),
            ),
            (Windows, r"\\server\share", Some("file://server/share")),
            (
                Windows,
                r"\\?\UNC\server\share\a.rs",
                Some("file://server/share/a.rs"),
            ),
            // No URI form.
            (Windows, r"C:", None),
            (Windows, r"C:a.rs", None),
            (Windows, r"\Users\a.rs", None),
            (Windows, r"a\b.rs", None),
            (Windows, r"\\.\pipe\x", None),
            (Windows, r"\\server", None),
        ];
        for &(platform, path, uri) in table {
            assert_eq!(
                from_path(path, platform).as_deref(),
                uri,
                "{platform:?} {path}"
            );
            if let Some(uri) = uri {
                let parsed: Result<lsp_types::Uri, _> = uri.parse();
                assert!(parsed.is_ok(), "lsp-types takes {uri}");
            }
        }
    }

    #[test]
    fn uris_as_paths() {
        let table: &[(Platform, &str, Option<&str>)] = &[
            // Unix.
            (Unix, "file:///home/me/a.rs", Some("/home/me/a.rs")),
            (Unix, "file://localhost/home/me/a.rs", Some("/home/me/a.rs")),
            (Unix, "FILE:///home/me/a.rs", Some("/home/me/a.rs")),
            (Unix, "file:/home/me/a.rs", Some("/home/me/a.rs")),
            (Unix, "file:///", Some("/")),
            (Unix, "file://", Some("/")),
            (Unix, "file:///my%20dir/a%20b.rs", Some("/my dir/a b.rs")),
            (
                Unix,
                "file:///na%c3%afve/%E6%97%A5.rs",
                Some("/naïve/日.rs"),
            ),
            (Unix, "file:///w/[id]/page.tsx", Some("/w/[id]/page.tsx")),
            (Unix, "file:///w/a.ts#L10,4", Some("/w/a.ts")),
            (Unix, "file:///w/a.ts?x=1", Some("/w/a.ts")),
            (Unix, "file:///w/100%25", Some("/w/100%")),
            (Unix, "file:///w/100%", Some("/w/100%")),
            (Unix, "file:///c:/Users/a.rs", Some("/c:/Users/a.rs")),
            (Unix, "file://server/share/a.rs", None),
            (Unix, "file:///a%2Fb", None),
            (Unix, "file:///a%00b", None),
            (Unix, "file:///a%FFb", None),
            (Unix, "https://example.com/a.rs", None),
            (Unix, "untitled:Untitled-1", None),
            (Unix, "file:relative", None),
            // Windows drives in every spelling, read with an upper case letter.
            (
                Windows,
                "file:///c:/Users/me/a.rs",
                Some(r"C:\Users\me\a.rs"),
            ),
            (
                Windows,
                "file:///C:/Users/me/a.rs",
                Some(r"C:\Users\me\a.rs"),
            ),
            (
                Windows,
                "file:///c%3A/Users/me/a.rs",
                Some(r"C:\Users\me\a.rs"),
            ),
            (
                Windows,
                "file:///C%3a/Users/me/a.rs",
                Some(r"C:\Users\me\a.rs"),
            ),
            (
                Windows,
                "file:///c|/Users/me/a.rs",
                Some(r"C:\Users\me\a.rs"),
            ),
            (Windows, "file://localhost/c:/a.rs", Some(r"C:\a.rs")),
            (Windows, "file:///c:", Some(r"C:\")),
            (Windows, "file:///c:/", Some(r"C:\")),
            (
                Windows,
                "file:///c%3A/My%20Files/na%C3%AFve.rs",
                Some(r"C:\My Files\naïve.rs"),
            ),
            (Windows, "file:///c:/a.ts#L3", Some(r"C:\a.ts")),
            // UNC paths, as a host or in the path.
            (
                Windows,
                "file://server/share/dir/a.rs",
                Some(r"\\server\share\dir\a.rs"),
            ),
            (
                Windows,
                "file:////server/share/dir/a.rs",
                Some(r"\\server\share\dir\a.rs"),
            ),
            (
                Windows,
                "file://server/my%20share/a%20b.rs",
                Some(r"\\server\my share\a b.rs"),
            ),
            (Windows, "file://server/share", Some(r"\\server\share")),
            // Not a Windows path.
            (Windows, "file:///home/me/a.rs", None),
            (Windows, "file:///", None),
            (Windows, "file://server/", None),
            (Windows, "file:///c:/a%5Cb", None),
            (Windows, "file:///c:/a%2Fb", None),
            (Windows, "https://example.com/a.rs", None),
        ];
        for &(platform, uri, path) in table {
            assert_eq!(
                to_path(uri, platform).as_deref(),
                path,
                "{platform:?} {uri}"
            );
        }
    }

    #[test]
    fn a_path_comes_back_from_its_uri() {
        let unix = [
            "/home/me/a.rs",
            "/",
            "/my dir/a b.rs",
            "/tmp/naïve/日本.rs",
            "/w/[id]/100%/a#b?c;d",
            r"/w/back\slash",
        ];
        for path in unix {
            let uri = from_path(path, Unix).unwrap();
            assert_eq!(to_path(&uri, Unix).as_deref(), Some(path), "{uri}");
        }
        let windows = [
            r"C:\Users\me\a.rs",
            r"C:\",
            r"C:\My Files\naïve 日本.rs",
            r"\\server\share\dir\a b.rs",
            r"\\server\share",
            r"Z:\w\[id]\100%\a#b.rs",
        ];
        for path in windows {
            let uri = from_path(path, Windows).unwrap();
            assert_eq!(to_path(&uri, Windows).as_deref(), Some(path), "{uri}");
        }
        // A lower case drive comes back in upper case, the form Windows gives.
        let uri = from_path(r"c:\a.rs", Windows).unwrap();
        assert_eq!(to_path(&uri, Windows).as_deref(), Some(r"C:\a.rs"));
    }

    #[test]
    fn a_uri_lsp_types_refuses_is_repaired() {
        // What lsp-types refuses, as rust-analyzer writes it through `url`.
        let raw = "file:///w/[id]/a|b.rs";
        assert!(raw.parse::<lsp_types::Uri>().is_err());
        let mended = repair(raw).unwrap();
        assert_eq!(mended, "file:///w/%5Bid%5D/a%7Cb.rs");
        assert!(mended.parse::<lsp_types::Uri>().is_ok());
        // The same text WEEP sent for that path.
        assert_eq!(
            from_path("/w/[id]/a|b.rs", Unix).as_deref(),
            Some(mended.as_str())
        );
        assert_eq!(
            repair("file:///a b/naïve.rs#L1").as_deref(),
            Some("file:///a%20b/na%C3%AFve.rs#L1")
        );
        assert_eq!(
            repair("file:///100%/x").as_deref(),
            Some("file:///100%25/x")
        );
        // A raw backslash, as some servers on Windows write a path.
        let mended = repair(r"file:///C:\Users\me\a.rs").unwrap();
        assert_eq!(mended, "file:///C:/Users/me/a.rs");
        assert_eq!(
            to_path(&mended, Windows).as_deref(),
            Some(r"C:\Users\me\a.rs")
        );
        // What needs nothing, or is no file URI.
        assert_eq!(repair("file:///c:/a%20b.rs"), None);
        assert_eq!(repair("https://x.org/[a]"), None);
        assert_eq!(repair("file"), None);
    }

    #[test]
    fn a_message_has_its_uris_repaired_and_nothing_else() {
        let mut message = serde_json::json!({
            "uri": "file:///w/[a]/x.rs",
            "diagnostics": [{
                "message": "file:///w/[a] stays",
                "relatedInformation": [{"location": {"uri": "file:///w/[a]/y.rs"}}],
                "codeDescription": {"href": "file:///w/[a]/doc.html"}
            }],
            "edit": {"changes": {"file:///w/[a]/x.rs": [{"newText": "file:///[b]"}]}},
            "relatedDocuments": {"file:///w/[a]/z.rs": {"kind": "full", "items": []}},
            "insertText": "file:///[c]"
        });
        repair_json(&mut message);
        assert_eq!(
            message,
            serde_json::json!({
                "uri": "file:///w/%5Ba%5D/x.rs",
                "diagnostics": [{
                    "message": "file:///w/[a] stays",
                    "relatedInformation": [{"location": {"uri": "file:///w/%5Ba%5D/y.rs"}}],
                    "codeDescription": {"href": "file:///w/%5Ba%5D/doc.html"}
                }],
                "edit": {"changes": {"file:///w/%5Ba%5D/x.rs": [{"newText": "file:///[b]"}]}},
                "relatedDocuments": {"file:///w/%5Ba%5D/z.rs": {"kind": "full", "items": []}},
                "insertText": "file:///[c]"
            })
        );
    }

    /// A drive's URI as a Node.js server answers (`c%3A`, VS Code's form)
    /// or in upper case is put in the form WEEP sends, so the two compare
    /// equal; on Windows alone, as part of a message's mending.
    #[test]
    fn a_drives_uri_is_put_in_weeps_form_on_windows() {
        for (given, want) in [
            (
                "file:///c%3A/Users/me/a.ts",
                Some("file:///c:/Users/me/a.ts"),
            ),
            ("file:///C%3a/a.ts", Some("file:///c:/a.ts")),
            ("file:///C:/a%20b.ts", Some("file:///c:/a%20b.ts")),
            ("file:///D|/a.ts", Some("file:///d:/a.ts")),
            ("file://localhost/C:/a.ts", Some("file:///c:/a.ts")),
            ("file:///c%3A", Some("file:///c:")),
            ("file:///c:/a.ts", None),
            ("file:///cd/a.ts", None),
            ("file:///c%3Ab/a.ts", None),
            ("file://server/share/a.ts", None),
            ("https:///c%3A/a", None),
        ] {
            assert_eq!(drive_form(given).as_deref(), want, "{given}");
        }
        let vtsls = || {
            serde_json::json!({
                "uri": "file:///c%3A/w/a.ts",
                "diagnostics": [{"relatedInformation": [{"location": {"uri": "file:///C%3A/w/[b].ts"}}]}],
                "edit": {"changes": {"file:///c%3A/w/a.ts": []}},
                "message": "file:///c%3A/w stays"
            })
        };
        let mut on_windows = vtsls();
        repair_json_on(&mut on_windows, Windows);
        assert_eq!(
            on_windows,
            serde_json::json!({
                "uri": "file:///c:/w/a.ts",
                "diagnostics": [{"relatedInformation": [{"location": {"uri": "file:///c:/w/%5Bb%5D.ts"}}]}],
                "edit": {"changes": {"file:///c:/w/a.ts": []}},
                "message": "file:///c%3A/w stays"
            })
        );
        assert_eq!(
            on_windows["uri"].as_str(),
            from_path(r"C:\w\a.ts", Windows).as_deref()
        );
        // Elsewhere only RFC 3986's mending.
        let mut on_unix = vtsls();
        repair_json_on(&mut on_unix, Unix);
        assert_eq!(on_unix["uri"], "file:///c%3A/w/a.ts");
        assert_eq!(
            on_unix["diagnostics"][0]["relatedInformation"][0]["location"]["uri"],
            "file:///C%3A/w/%5Bb%5D.ts"
        );
    }
}
