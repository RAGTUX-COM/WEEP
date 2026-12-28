/**
 * @file HTTP request files (`.http`, `.rest`) for tree-sitter: the format of
 * the JetBrains IDEs' HTTP client.
 * @license MIT
 */

/// <reference types="tree-sitter-cli/dsl" />
// @ts-check

// The grammar reads lines. A newline is a token, never whitespace, and every
// rule that ends a line has a twin without its newline that only the end of
// the file can follow, so a file whose last line is still being typed parses
// without an error.
//
// What a line is depends on where it is:
//
// - at the top: a separator, a comment, a file variable, a pre-request
//   script, or a request's first line;
// - under a request's first line: headers (and comments), up to a blank line;
// - under that blank line: the body, up to the next `###`. Only a `###`
//   ends it: a `#` or a method there is the body's text.

const METHODS = [
  'GET',
  'POST',
  'PUT',
  'DELETE',
  'PATCH',
  'HEAD',
  'OPTIONS',
  'TRACE',
  'CONNECT',
  'GRAPHQL',
  'WEBSOCKET',
  'GRPC',
];

// A run of text on one line that stops at a `{`, with no space at its ends.
const TEXT = /[^\s{]([^\n{]*[^\s{])?/;
// The rest of a line, with no space at its ends.
const REST = /[^\s]([^\n]*[^\s])?/;

module.exports = grammar({
  name: 'http',

  extras: _ => [/[ \t\r]/],

  conflicts: _ => [],

  rules: {
    source_file: $ => seq(repeat($._line), optional($._last_line)),

    _line: $ =>
      choice(
        $._nl,
        seq($._item, $._nl),
        $.request,
        // A request with a body ends at a separator, or at the file's end.
        seq(alias($._request_with_body, $.request), $.request_separator, $._nl),
      ),

    // The file's last line, when no newline ends it.
    _last_line: $ =>
      choice(
        $._item,
        alias($._request_open, $.request),
        alias($._request_with_body, $.request),
        alias($._request_with_body_open, $.request),
        seq(alias($._request_with_body, $.request), $.request_separator),
      ),

    _item: $ =>
      choice(
        $.request_separator,
        $.comment,
        $.variable_declaration,
        $.pre_request_script,
      ),

    // `### name`
    request_separator: $ => seq($._separator, optional($.separator_name)),
    _separator: _ => token(prec(3, '###')),
    separator_name: _ => REST,

    // `# text`, `// text`, `# @name value`, `# @no-redirect`
    comment: $ =>
      seq(
        choice(token(prec(2, '#')), token(prec(2, '//'))),
        optional(choice($.tag, $._comment_text)),
      ),
    _comment_text: _ => /([^\s@]|@[^A-Za-z_\n])[^\n]*|@/,
    tag: $ => seq($.tag_name, optional('='), optional($.tag_value)),
    tag_name: _ => /@[A-Za-z_][\w-]*/,
    tag_value: _ => /[^\s=]([^\n]*[^\s])?/,

    // `@name = value`
    variable_declaration: $ =>
      seq(
        token(prec(2, '@')),
        $.variable_name,
        optional(seq('=', optional($.variable_value))),
      ),
    variable_name: _ => /[^\s={}]+/,
    variable_value: $ => text($),

    // `{{name}}`
    variable: $ =>
      seq(
        '{{',
        optional(
          alias(token(prec(1, /[^\s{}]([^\n{}]*[^\s{}])?/)), $.variable_name),
        ),
        optional(token(prec(1, '}}'))),
      ),

    // `< {% script %}` above a request's first line.
    pre_request_script: $ =>
      seq(alias(token(prec(2, /<[ \t]*\{%/)), '< {%'), script($)),

    // A request with no blank line under its headers.
    request: $ => prec(-1, seq($._request_line, $._nl, repeat($._header_line))),

    _request_open: $ =>
      choice(
        $._request_line,
        seq(
          $._request_line,
          $._nl,
          repeat($._header_line),
          choice($.header, $.comment),
        ),
      ),

    _request_with_body: $ =>
      seq(
        $._head,
        repeat($._nl),
        optional($.body),
        repeat(seq($._after_body, $._nl, repeat($._nl), optional($.body))),
      ),

    _request_with_body_open: $ =>
      seq(
        $._head,
        repeat($._nl),
        choice(
          alias($._body_open, $.body),
          seq(
            optional($.body),
            repeat(seq($._after_body, $._nl, repeat($._nl), optional($.body))),
            $._after_body,
            optional(
              seq($._nl, repeat($._nl), alias($._body_open, $.body)),
            ),
          ),
        ),
      ),

    // A request's lines down to the blank line under its headers. A line of
    // spaces alone under the first line is that blank line, not the target
    // going on.
    _head: $ =>
      choice(
        seq($._request_line, $._nl, repeat($._header_line), $._nl),
        seq($._request_line, $._blank_line),
      ),
    _blank_line: _ => /\n[ \t\r]+\n/,

    // `[METHOD] target [HTTP/1.1]`
    _request_line: $ =>
      choice(
        seq($.method, optional($.target), optional($.http_version)),
        seq($.target, optional($.http_version)),
      ),

    method: _ => choice(...METHODS),

    // The target goes on over the indented lines under it.
    target: $ =>
      seq($._target_part, repeat(choice($._target_part, $._continuation))),
    _target_part: $ => choice($.variable, $._target_text, '{'),
    _target_text: _ => /[^\s{]+/,
    _continuation: _ => /\n[ \t]+/,

    http_version: _ => token(prec(1, /HTTP\/\d+(\.\d+)?/)),

    _header_line: $ => seq(choice($.header, $.comment), $._nl),

    // `Name: value`
    header: $ =>
      seq($.header_name, optional(seq(':', optional($.header_value)))),
    header_name: _ => token(prec(1, /[\w!$%&'*+.^`|~-]+/)),
    header_value: $ => text($),

    // The message's text: every line under the blank line, the lines that
    // name an input file as nodes in it.
    body: $ => seq($._body_line, $._nl, repeat(seq(optional($._body_line), $._nl))),
    _body_open: $ =>
      seq(
        optional(
          seq($._body_line, $._nl, repeat(seq(optional($._body_line), $._nl))),
        ),
        $._body_line,
      ),
    _body_line: $ => choice($.input_file, text($)),

    // `< ./input.json`
    input_file: $ => seq(alias(token(prec(2, /<[ \t]+/)), '<'), optional($.path)),

    _after_body: $ =>
      choice($.response_handler, $.handler_file, $.response_redirect),

    // `> {% script %}`
    response_handler: $ =>
      seq(alias(token(prec(3, />[ \t]*\{%/)), '> {%'), script($)),

    // `> ./handler.js`
    handler_file: $ => seq(alias(token(prec(2, />[ \t]+/)), '>'), optional($.path)),

    // `>> ./out.json`, `>>! ./out.json`
    response_redirect: $ =>
      seq(choice(token(prec(2, '>>')), token(prec(2, '>>!'))), optional($.path)),

    path: $ => text($),

    // A script's text, up to its `%}`.
    script: _ => /([^%]|%+[^%}])+/,

    _nl: _ => /\n/,
  },
});

/**
 * Text on one line with `{{variables}}` in it.
 *
 * @param {GrammarSymbols<string>} $
 */
function text($) {
  return repeat1(choice($.variable, TEXT, '{'));
}

/**
 * A script's inside and its closing `%}`, either of which may be missing.
 *
 * @param {GrammarSymbols<string>} $
 */
function script($) {
  return seq(optional($.script), optional(alias(/%+\}/, '%}')));
}
