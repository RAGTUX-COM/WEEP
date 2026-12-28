; A request's first line.
(method) @keyword
(target) @text.uri
(http_version) @number
; A response's status line (`HTTP/1.1 200 OK`, WEEP's response documents)
; is no address.
((target) @keyword
 (#match? @keyword "^HTTP/[0-9.]+[ \t]+[0-9][0-9][0-9]"))

; Headers.
(header_name) @property
(header ":" @punctuation.delimiter)
(header_value) @string

; Separators and comments; a comment's tag (`# @name value`).
(request_separator) @comment
(separator_name) @text.title
(comment) @comment
(tag_name) @attribute
(tag "=" @operator)
(tag_value) @string

; File variables and their uses.
(variable_declaration "@" @variable)
(variable_declaration (variable_name) @variable)
(variable_declaration "=" @operator)
(variable_value) @string
(variable ["{{" "}}"] @punctuation.special)
(variable (variable_name) @variable)
((variable (variable_name) @variable.builtin)
 (#match? @variable.builtin "^\\$"))

; Scripts, files and redirects round a body.
["< {%" "> {%" "%}"] @punctuation.special
["<" ">" ">>" ">>!"] @operator
(path) @string.special
