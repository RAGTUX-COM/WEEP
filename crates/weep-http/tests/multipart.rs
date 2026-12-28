//! A request's body as its bytes: a multipart one read back by a parser
//! that takes only what RFC 2046 and RFC 7578 write, and a plain one with a
//! file among its text.

use weep_http::{parse, resolve, Options, Source};

/// The body the first request of `text` is sent with, from a folder that
/// has `input.txt` (no line end at its end) and `lines.txt` (blank ones).
fn body(text: &str) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("input.txt"), INPUT).unwrap();
    std::fs::write(dir.path().join("lines.txt"), LINES).unwrap();
    let file = parse(text);
    let source = Source {
        file: &file,
        path: &dir.path().join("a.http"),
        root: dir.path(),
        environment: None,
        options: Options::default(),
    };
    resolve(&file.requests[0], &source).unwrap().body
}

const INPUT: &[u8] = b"\x89 not\r\ntext \xff";
const LINES: &[u8] = b"\n--b is no boundary here\n\n";

/// A part's `Content-Disposition` parameters and its content.
type Part = (String, Vec<u8>);

/// Reads `body` strictly: it begins with the delimiter, every line outside
/// the contents ends with CRLF, each part has headers, a blank line and its
/// content, and nothing follows the closing delimiter but one CRLF.
fn read(body: &[u8], boundary: &str) -> Result<Vec<Part>, String> {
    let line = |rest: &mut &[u8]| -> Result<String, String> {
        let end = rest.windows(2).position(|w| w == b"\r\n");
        let end = end.ok_or("a line without its CRLF")?;
        let line = String::from_utf8(rest[..end].to_vec()).map_err(|e| e.to_string())?;
        *rest = &rest[end + 2..];
        if line.contains(['\r', '\n']) {
            return Err(format!("a bare CR or LF in {line:?}"));
        }
        Ok(line)
    };
    let mut rest = body;
    if line(&mut rest)? != format!("--{boundary}") {
        return Err("no delimiter first".into());
    }
    let mut parts = Vec::new();
    loop {
        let mut disposition = None;
        loop {
            let header = line(&mut rest)?;
            if header.is_empty() {
                break;
            }
            let (name, value) = header
                .split_once(':')
                .ok_or_else(|| format!("no header: {header:?}"))?;
            if name.eq_ignore_ascii_case("content-disposition") {
                let value = value.trim().strip_prefix("form-data; ");
                disposition = Some(value.ok_or("no form-data")?.to_string());
            }
        }
        let delimiter = format!("\r\n--{boundary}");
        let end = rest
            .windows(delimiter.len())
            .position(|w| w == delimiter.as_bytes())
            .ok_or("a part without an end")?;
        parts.push((
            disposition.ok_or("no Content-Disposition")?,
            rest[..end].to_vec(),
        ));
        rest = &rest[end + delimiter.len()..];
        match rest {
            b"--" | b"--\r\n" => return Ok(parts),
            _ if rest.starts_with(b"\r\n") => rest = &rest[2..],
            _ => return Err("something after a delimiter".into()),
        }
    }
}

fn part(disposition: &str, content: &[u8]) -> Part {
    (disposition.to_string(), content.to_vec())
}

#[test]
fn a_file_goes_as_a_part_of_its_own() {
    let sent = body(
        "POST http://h/up\nContent-Type: multipart/form-data; boundary=b\n\n--b\nContent-Disposition: form-data; name=\"f\"; filename=\"x\"\nContent-Type: image/png\n\n< ./input.txt\n--b--\n",
    );
    assert_eq!(
        read(&sent, "b").unwrap(),
        [part("name=\"f\"; filename=\"x\"", INPUT)],
        "{:?}",
        String::from_utf8_lossy(&sent)
    );
}

/// The example of WebStorm's help, "Use multipart/form-data content type".
#[test]
fn the_documented_form_is_a_message_a_strict_reader_takes() {
    let text = r#"POST https://example.com/api/upload HTTP/1.1
Content-Type: multipart/form-data; boundary=boundary

--boundary
Content-Disposition: form-data; name="first"; filename="input.txt"

// The 'input.txt' file will be uploaded
< ./input.txt

--boundary
Content-Disposition: form-data; name="second"; filename="input-second.txt"

// A temporary 'input-second.txt' file with the 'Text' content will be created and uploaded
Text
--boundary
Content-Disposition: form-data; name="third";

// The 'input.txt' file contents will be sent as plain text.
< ./input.txt
--boundary--
"#;
    let parts = [
        part("name=\"first\"; filename=\"input.txt\"", INPUT),
        part("name=\"second\"; filename=\"input-second.txt\"", b"Text"),
        part("name=\"third\";", INPUT),
    ];
    // With Windows' line ends, a quoted boundary, one a variable gives.
    for text in [
        text.to_string(),
        text.replace('\n', "\r\n"),
        text.replace("boundary=boundary", "charset=utf-8; boundary=\"boundary\""),
        format!("@b = boundary\n{}", text.replace("=boundary", "={{b}}")),
    ] {
        assert_eq!(read(&body(&text), "boundary").unwrap(), parts, "{text}");
    }
}

#[test]
fn what_a_part_holds_is_left_as_written() {
    // Blank lines and a later `//` line are the content's, and so are a
    // file's own line ends.
    let sent = body(
        "POST http://h\nContent-Type: multipart/form-data; boundary=b\n\n--b\nContent-Disposition: form-data; name=\"t\"\n\n\none\n// two\n\n--b\nContent-Disposition: form-data; name=\"e\"\n\n\n--b\nContent-Disposition: form-data; name=\"m\"\n\nbefore\n\n< ./lines.txt\nafter\n--b--\n",
    );
    let mixed = [b"before\r\n\r\n", LINES, b"\r\nafter"].concat();
    assert_eq!(
        read(&sent, "b").unwrap(),
        [
            part("name=\"t\"", b"\r\none\r\n// two\r\n"),
            part("name=\"e\"", b""),
            part("name=\"m\"", &mixed),
        ],
        "{:?}",
        String::from_utf8_lossy(&sent)
    );
}

#[test]
fn a_plain_body_keeps_the_blank_lines_round_a_file() {
    let sent = |body_text: &str| body(&format!("POST http://h\n\n{body_text}"));
    let with = |before: &str, after: &str| [before.as_bytes(), INPUT, after.as_bytes()].concat();
    assert_eq!(
        sent("above\n\n< ./input.txt\n\n\nbelow\n"),
        with("above\n\n", "\n\n\nbelow")
    );
    assert_eq!(sent("above\n< ./input.txt\n"), with("above\n", ""));
    // At the body's two ends they are not the body's, a handler or not.
    assert_eq!(sent("\n\n< ./input.txt\n\n> {% x %}\n\n"), with("", ""));
    assert_eq!(sent("text\n\n> {% x %}\n"), b"text");
    // `//` is a comment in a multipart part alone.
    assert_eq!(sent("// a\n< ./input.txt\n"), with("// a\n", ""));
}
