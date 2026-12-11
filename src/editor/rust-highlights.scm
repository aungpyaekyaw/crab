; VS Code Dark+ syntax roles. Specific patterns precede identifier fallbacks.
(escape_sequence) @escape
[(line_comment) (block_comment)] @comment
[(string_literal) (raw_string_literal) (char_literal)] @string
[(integer_literal) (float_literal)] @number
(boolean_literal) @keyword

(type_identifier) @type
(primitive_type) @type
(lifetime) @variable
(self) @keyword
(super) @keyword
(crate) @keyword
(mutable_specifier) @keyword

(function_item name: (identifier) @function)
(function_signature_item name: (identifier) @function)
(call_expression function: (identifier) @function)
(call_expression function: (field_expression field: (field_identifier) @function))
(call_expression function: (scoped_identifier name: (identifier) @function))
(generic_function function: (identifier) @function)
(generic_function function: (scoped_identifier name: (identifier) @function))
(generic_function function: (field_expression field: (field_identifier) @function))
(macro_invocation macro: (identifier) @function)
(macro_invocation macro: (scoped_identifier name: (identifier) @function))
(macro_invocation "!" @function)
(macro_definition name: (identifier) @function)
(attribute (identifier) @function)

(const_item name: (identifier) @constant)
(static_item name: (identifier) @constant)
(enum_variant name: (identifier) @constant)
((identifier) @constant (#match? @constant "^[A-Z][A-Z0-9_]+$"))
((identifier) @type (#match? @type "^[A-Z]"))

["if" "else" "match" "for" "in" "while" "loop" "break" "continue"
 "return" "yield" "await" "use"] @control
["as" "async" "const" "default" "dyn" "enum" "extern" "fn" "gen"
 "impl" "let" "macro_rules!" "mod" "move" "pub" "raw" "ref" "static"
 "struct" "trait" "type" "union" "unsafe" "where"] @keyword

[(identifier) (field_identifier) (shorthand_field_identifier)] @variable
; Anonymous tokens (operators, delimiters, brackets) use the VS Code foreground.
("_") @punctuation
["(" ")" "[" "]" "{" "}" "::" ":" "." "," ";" "!" "?" "#"
 "*" "&" "'" "=" "==" "!=" "=>" "->" "+" "-" "/" "%" "<" ">"
 "<=" ">=" "&&" "||" "|" "^" "<<" ">>" "+=" "-=" "*=" "/="
 "%=" "&=" "|=" "^=" "<<=" ">>=" ".." "..="] @punctuation
