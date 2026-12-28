//! The HTTP client's request files (`.http`, `.rest`): which files are
//! theirs, the tree of WEEP's own grammar, its highlight query on Fleet's
//! keys, a body's and a script's layers, the folds and the symbols.

use std::path::Path;
use weep_syntax::{Highlighter, Language, SymbolKind, SyntaxTree};

const REQUESTS: &str = r#"@host = https://example.com
@id = {{$uuid}}

### Create an item
# @name createItem
# @no-redirect
< {% request.variables.set("n", 1) %}
POST {{host}}/items
  ?dry=1 HTTP/1.1
Content-Type: application/json
// X-Off: 1
Authorization: Bearer {{token}}

{
  "name": "{{name}}",
  "tags": [
    1
  ]
}

> {%
  client.test("created", function () {
    client.assert(response.status === 201);
  });
%}
>> out.json

### Plain text
PUT {{host}}/notes/1
Content-Type: text/plain

{ not json }
< ./note.txt

###
GET {{host}}/items
Accept: application/json

###
// The short form.
https://example.com/health
"#;

fn at(text: &str, needle: &str) -> usize {
    text.find(needle).unwrap_or_else(|| panic!("{needle}"))
}

/// The keys painting the first byte of `needle` in `text`.
fn paint_in(text: &str, needle: &str) -> Vec<&'static str> {
    let spans = Highlighter::new().highlight(Language::Http, text.as_bytes());
    let at = at(text, needle);
    spans
        .iter()
        .filter(|s| s.range.start <= at && at < s.range.end)
        .map(|s| s.attribute)
        .collect()
}

fn paint(needle: &str) -> Vec<&'static str> {
    paint_in(REQUESTS, needle)
}

fn parse(text: &str) -> SyntaxTree {
    SyntaxTree::parse(Language::Http, text).unwrap()
}

/// The layers of `text`: each one's grammar and the text it was parsed in,
/// its pieces joined by `…`.
fn layers(text: &str) -> Vec<(&'static str, String)> {
    parse(text)
        .layers()
        .iter()
        .map(|l| {
            let pieces: Vec<&str> = l.ranges().iter().map(|r| &text[r.clone()]).collect();
            (l.language().grammar(), pieces.join("…"))
        })
        .collect()
}

#[test]
fn http_and_rest_files_are_request_files() {
    for path in ["api.http", "x/requests.rest", "x/API.HTTP"] {
        assert_eq!(
            Language::from_path(Path::new(path)),
            Some(Language::Http),
            "{path}"
        );
    }
    assert_eq!(Language::from_path(Path::new("http")), None);
    assert_eq!(Language::Http.display_name(), "HTTP");
    assert_eq!(Language::Http.line_comment(), Some("# "));
    assert_eq!(Language::Http.block_comment(), None);
    // What is wrong with a request is said when it is sent.
    assert!(!Language::Http.reports_syntax_errors());
    assert_eq!(Language::from_fence("http"), Some(Language::Http));
}

#[test]
fn the_sample_parses_whole_into_its_requests() {
    let tree = parse(REQUESTS);
    let root = tree.tree().root_node();
    assert!(!root.has_error(), "{}", root.to_sexp());
    let mut cursor = root.walk();
    let kinds: Vec<&str> = root.named_children(&mut cursor).map(|n| n.kind()).collect();
    assert_eq!(
        kinds,
        [
            "variable_declaration",
            "variable_declaration",
            "request_separator",
            "comment",
            "comment",
            "pre_request_script",
            "request",
            "request_separator",
            "request",
            "request_separator",
            "request",
            "request_separator",
            "comment",
            "request",
        ]
    );
    let first = root.named_child(6).unwrap();
    assert_eq!(
        first.to_sexp(),
        "(request (method) (target (variable (variable_name))) (http_version) \
         (header (header_name) (header_value)) (comment) \
         (header (header_name) (header_value (variable (variable_name)))) \
         (body (variable (variable_name))) (response_handler (script)) \
         (response_redirect (path)))"
    );
    let second = root.named_child(8).unwrap();
    assert_eq!(
        second.to_sexp(),
        "(request (method) (target (variable (variable_name))) \
         (header (header_name) (header_value)) (body (input_file (path))))"
    );
}

#[test]
fn a_requests_parts_paint_on_fleets_keys() {
    assert_eq!(paint("POST"), ["keyword"]);
    assert_eq!(paint("/items\n  ?dry"), ["link"]);
    assert_eq!(paint("?dry=1"), ["link"]);
    assert_eq!(paint("https://example.com/health"), ["link"]);
    assert_eq!(paint("HTTP/1.1"), ["number"]);
    assert_eq!(paint("Content-Type"), ["identifier.field"]);
    assert_eq!(paint(": application/json"), ["punctuation"]);
    assert_eq!(paint("application/json"), ["string"]);
    assert_eq!(paint("Bearer"), ["string"]);
}

#[test]
fn separators_comments_tags_and_variables_paint_as_such() {
    assert_eq!(paint("### Create"), ["comment"]);
    assert_eq!(paint("Create an item"), ["markup.heading"]);
    assert_eq!(paint("# @name"), ["comment"]);
    assert_eq!(paint("@name"), ["metadata"]);
    assert_eq!(paint("createItem"), ["string"]);
    assert_eq!(paint("@no-redirect"), ["metadata"]);
    assert_eq!(paint("// X-Off"), ["comment"]);
    assert_eq!(paint("// The short"), ["comment"]);
    // A file variable and its value.
    assert_eq!(paint("@host"), ["identifier.variable"]);
    assert_eq!(paint("host ="), ["identifier.variable"]);
    assert_eq!(paint("= https"), ["punctuation.operator"]);
    assert_eq!(paint("https://example.com\n"), ["string"]);
    // A placeholder wherever it stands; a dynamic one (`$uuid`) apart.
    assert_eq!(paint("{{host}}/items\n"), ["punctuation"]);
    assert_eq!(paint("host}}/items\n"), ["identifier.variable"]);
    assert_eq!(paint("token}}"), ["identifier.variable"]);
    assert_eq!(paint("$uuid"), ["identifier.this"]);
    assert_eq!(paint("name}}\","), ["identifier.variable"]);
}

#[test]
fn scripts_files_and_redirects_paint_as_such() {
    assert_eq!(paint("< {%"), ["punctuation"]);
    assert_eq!(paint("%}\nPOST"), ["punctuation"]);
    assert_eq!(paint("> {%"), ["punctuation"]);
    assert_eq!(paint(">> out"), ["punctuation.operator"]);
    assert_eq!(paint("out.json"), ["string"]);
    assert_eq!(paint("< ./note"), ["punctuation.operator"]);
    assert_eq!(paint("./note.txt"), ["string"]);
}

#[test]
fn a_json_body_is_a_json_layer_and_a_script_javascript() {
    let found = layers(REQUESTS);
    let grammars: Vec<&str> = found.iter().map(|(g, _)| *g).collect();
    assert_eq!(grammars, ["javascript", "json", "javascript"]);
    // The placeholder is the request file's node, not the layer's text.
    assert!(
        found[1].1.starts_with("{\n  \"name\": \"…\",\n"),
        "{}",
        found[1].1
    );
    assert_eq!(found[0].1, " request.variables.set(\"n\", 1) ");
    // JSON's keys in the body, JavaScript's in the scripts.
    assert_eq!(paint("\"name\""), ["key.json"]);
    assert_eq!(paint("1\n  ]"), ["number"]);
    assert_eq!(paint("function ()"), ["keyword"]);
    assert_eq!(paint("\"created\""), ["string"]);
    assert_eq!(paint("\"n\", 1"), ["string"]);
    // A body under another content type is text, whatever it starts with.
    assert_eq!(paint("{ not json }"), Vec::<&str>::new());
    assert_eq!(paint("not json"), Vec::<&str>::new());
}

#[test]
fn a_body_with_no_content_type_is_told_by_its_start() {
    let json = "POST /a\n\n[1, {{n}}]\n";
    assert_eq!(layers(json), [("json", "[1, …]\n".to_string())]);
    assert_eq!(paint_in(json, "1,"), ["number"]);
    let text = "POST /a\n\nhello {world}\n";
    assert_eq!(layers(text), []);
    // A placeholder is no object.
    assert_eq!(layers("POST /a\n\n{{body}}\n"), []);
    let xml = "POST /a\nContent-Type: application/xml\n\n<a b=\"1\">{{t}}</a>\n";
    assert_eq!(layers(xml)[0].0, "html");
    assert_eq!(paint_in(xml, "a b="), ["tagName.html"]);
    let untyped = "POST /a\n\n<a>t</a>\n";
    assert_eq!(layers(untyped)[0].0, "html");
    // The header's name in any case, and a `+json` type.
    let lower = "POST /a\ncontent-type: application/problem+json\n\n\"text\"\n";
    assert_eq!(layers(lower), [("json", "\"text\"\n".to_string())]);
}

#[test]
fn a_layers_errors_are_no_problems() {
    // `{{n}}` leaves `"n": }` to the JSON grammar.
    let text = "POST /a\nContent-Type: application/json\n\n{\"n\": {{n}}}\n";
    let tree = parse(text);
    assert_eq!(tree.layers().len(), 1);
    assert!(tree.layers()[0].tree().root_node().has_error());
    assert!(tree.layers()[0].is_fragment());
    assert!(tree.errors().is_empty());
    assert!(tree.problems().is_empty());
    // A comment toggle in a body takes the request file's mark.
    assert_eq!(tree.language_at(at(text, "\"n\"")), Language::Http);
    // A script is a program of its own: its errors are JavaScript's.
    let script = "GET /a\n\n> {%\n  client.log(;\n%}\n";
    let tree = parse(script);
    assert_eq!(tree.language_at(at(script, "client")), Language::JavaScript);
    assert!(!tree.errors().is_empty());
}

#[test]
fn a_half_typed_file_has_no_problems() {
    for text in [
        "GET",
        "### n\nPOS",
        "POST /a\nContent-Ty",
        "POST /a\nContent-Type:",
        "POST /a\nAccept: {{",
        "POST {{ho",
        "POST /a\n\n{\"a\":",
        "POST /a\n\n< ",
        "POST /a\n\n>> ",
        "@host",
        "@host =",
        "# @name",
        "###",
        "GET /a\n\nbody\n###",
        "GET /a\r\nA: b\r\n\r\n{}\r\n",
        "< {% let a = 1;",
        "GET /a\n   \nbody",
    ] {
        let tree = parse(text);
        let root = tree.tree().root_node();
        assert!(!root.has_error(), "{text:?}: {}", root.to_sexp());
        assert!(tree.problems().is_empty(), "{text:?}");
    }
    // What the grammar cannot read is an error node, and still no problem.
    let odd = "@\nGET /a HTTP/1.1 more\nA: b\nget /c\n\n> {% a %} more\n";
    let tree = parse(odd);
    assert!(tree.tree().root_node().has_error());
    assert!(tree.errors().is_empty() && tree.problems().is_empty());
    assert_eq!(tree.symbols(odd).len(), 1);
}

#[test]
fn requests_and_long_scripts_fold() {
    let tree = parse(REQUESTS);
    let row = |needle: &str| REQUESTS[..at(REQUESTS, needle)].matches('\n').count();
    let folds: Vec<(usize, usize)> = tree
        .folds(REQUESTS)
        .iter()
        .map(|f| (f.start_row, f.end_row))
        .collect();
    assert_eq!(
        folds,
        [
            // The first request, to its redirect.
            (row("POST"), row(">> out.json")),
            // Its body's object and array, JSON's folds.
            (row("{\n  \"name\""), row("}\n\n> {%")),
            (row("\"tags\""), row("]\n}")),
            // The script between its marks, and JavaScript's blocks in it.
            (row("> {%"), row("%}\n>>")),
            (row("client.test"), row("});")),
            (row("client.test"), row("});")),
            // The second and the third request; the last is one line.
            (row("PUT"), row("< ./note.txt")),
            (row("GET {{host}}/items"), row("Accept: application/json")),
        ]
    );
    let script = &tree.folds(REQUESTS)[3];
    assert_eq!(
        &REQUESTS[script.inner.clone()],
        "\n  client.test(\"created\", function () {\n    client.assert(response.status === 201);\n  });\n"
    );
    // An open script folds to its last line.
    let open = "GET /a\n\n> {%\n  a();\n  b();\n";
    let folds = parse(open).folds(open);
    assert_eq!((folds[1].start_row, folds[1].end_row), (2, 4));
    // A script on one line does not.
    let short = "GET /a\n\n> {% a(); %}\n>> b\n";
    assert_eq!(parse(short).folds(short).len(), 1);
}

#[test]
fn its_symbols_are_its_requests() {
    let tree = parse(REQUESTS);
    let symbols = tree.symbols(REQUESTS);
    let listed: Vec<(&str, &str, SymbolKind, usize)> = symbols
        .iter()
        .map(|s| (s.name.as_str(), s.signature.as_str(), s.kind, s.row))
        .collect();
    let row = |needle: &str| REQUESTS[..at(REQUESTS, needle)].matches('\n').count();
    assert_eq!(
        listed,
        [
            // The tag's name over the separator's.
            (
                "createItem",
                "createItem",
                SymbolKind::Function,
                row("POST")
            ),
            ("Plain text", "Plain text", SymbolKind::Function, row("PUT")),
            (
                "GET {{host}}/items",
                "GET {{host}}/items",
                SymbolKind::Function,
                row("GET {{host}}/items")
            ),
            (
                "https://example.com/health",
                "https://example.com/health",
                SymbolKind::Function,
                row("https://example.com/health")
            ),
        ]
    );
    // Goto selects the name where it is written.
    assert_eq!(&REQUESTS[symbols[0].range.clone()], "createItem");
    assert_eq!(&REQUESTS[symbols[1].range.clone()], "Plain text");
    assert_eq!(&REQUESTS[symbols[2].range.clone()], "GET {{host}}/items");
    // `# @name = value`, a target over lines, a method alone.
    let more = "# @name = login\nPOST /a\n###\nGET /b\n  ?x=1\n  &y=2\n###\nDELETE";
    let names: Vec<String> = parse(more)
        .symbols(more)
        .into_iter()
        .map(|s| s.name)
        .collect();
    assert_eq!(names, ["login", "GET /b?x=1&y=2", "DELETE"]);
}

#[test]
fn the_tree_follows_edits() {
    // Typing a request line by line gives the tree a fresh parse gives.
    let mut text = String::new();
    let mut tree = parse(&text);
    for piece in [
        "### n\n",
        "POST /a\n",
        "Content-Type: application/json\n",
        "\n",
        "{\"a\": 1}\n",
        "> {% client.log(1) %}\n",
        "###\n",
        "GET /b",
    ] {
        text.push_str(piece);
        tree.reparse(&text);
        let fresh = parse(&text);
        assert_eq!(
            tree.tree().root_node().to_sexp(),
            fresh.tree().root_node().to_sexp(),
            "{text:?}"
        );
        assert_eq!(tree.layers().len(), fresh.layers().len(), "{text:?}");
    }
    assert_eq!(tree.layers().len(), 2);
}

/// A response as WEEP's response documents hold it
/// (`weep_http::show::response_document`).
const RESPONSE: &str = "HTTP/1.1 200 OK\ncontent-type: application/json; charset=utf-8\nx-served: yes\ncontent-length: 24\n\n{\n  \"ok\": true,\n  \"list\": [\n    1\n  ]\n}\n";

#[test]
fn a_response_paints_by_its_content_type_and_folds_its_headers() {
    let tree = parse(RESPONSE);
    assert!(!tree.tree().root_node().has_error());
    // The status line is no address; the headers as a request's.
    assert_eq!(paint_in(RESPONSE, "HTTP/1.1"), ["keyword"]);
    assert_eq!(paint_in(RESPONSE, "200"), ["keyword"]);
    assert_eq!(paint_in(RESPONSE, "content-type"), ["identifier.field"]);
    assert_eq!(paint_in(RESPONSE, "application/json"), ["string"]);
    // The body is JSON by the response's own content type.
    assert_eq!(
        layers(RESPONSE),
        [("json", RESPONSE[at(RESPONSE, "{")..].to_string())]
    );
    assert_eq!(paint_in(RESPONSE, "\"ok\""), ["key.json"]);
    assert_eq!(paint_in(RESPONSE, "true"), ["boolean"]);
    // Its first fold is the headers alone: rows 0 to 3, the body in view.
    let folds = tree.folds(RESPONSE);
    let headers = folds.iter().find(|f| f.start_row == 0).unwrap();
    assert_eq!(headers.end_row, 3);
    assert_eq!(
        &RESPONSE[headers.inner.clone()],
        "\ncontent-type: application/json; charset=utf-8\nx-served: yes\ncontent-length: 24"
    );
    // Its symbol (the status bar's crumb) is the status line as written.
    let symbols = tree.symbols(RESPONSE);
    assert_eq!(symbols.len(), 1);
    assert_eq!(symbols[0].name, "HTTP/1.1 200 OK");
    // HTML and XML bodies through the HTML grammar; text through none.
    let html = "HTTP/1.1 404 Not Found\ncontent-type: text/html\n\n<html><body>no</body></html>\n";
    assert_eq!(layers(html)[0].0, "html");
    let xml = "### a\nHTTP/1.1 200 OK\ncontent-type: application/xml\n\n<a b=\"c\"/>\n\n### b\nHTTP/1.1 200 OK\ncontent-type: text/plain\n\n{ plain }\n";
    assert_eq!(
        layers(xml).iter().map(|l| l.0).collect::<Vec<_>>(),
        ["html"]
    );
    // A request's address stays one.
    assert_eq!(paint("https://example.com/health"), ["link"]);
}
