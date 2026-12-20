; tree-sitter-json 0.24.8's queries/highlights.scm, then the pattern WEEP lays after it for the
; bundled grammar (`weep-syntax`'s lib.rs): the last pattern wins, so object keys get their own
; colour. The same query as the native grammar's, so the spans must be the same.
(pair
  key: (_) @string.special.key)

(string) @string

(number) @number

[
  (null)
  (true)
  (false)
] @constant.builtin

(escape_sequence) @escape

(comment) @comment

(pair key: (_) @string.special.key)
