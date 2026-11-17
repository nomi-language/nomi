package token

// TokenType represents the type of a lexical token.
type TokenType int

const (
	// Special
	ILLEGAL TokenType = iota
	EOF
	NEWLINE
	SEMICOLON

	// Literals
	INT
	FLOAT
	DECIMAL
	STRING

	// Identifiers
	IDENT      // lowercase start
	TYPE_IDENT // uppercase start
	// PATH is a file's full import path written as a qualifier, `db::posts`:
	// lowercase segments joined by `::` with no space around it. The lexer
	// never emits it; the parser joins IDENT COLONCOLON IDENT ... into one.
	PATH

	// Operators
	PLUS       // +
	MINUS      // -
	STAR       // *
	SLASH      // /
	PERCENT    // %
	BANG       // !
	QUESTION   // ? (postfix: propagate an Err or a None)
	EQ         // = (binding)
	DOT        // .
	COMMA      // ,
	COLON      // :
	COLONCOLON // :: (joins the segments of a file's path)
	ARROW      // ->
	PIPE       // |>
	FAT_ARROW  // =>
	BAR        // |
	DOTDOT     // .. (half-open range)
	DOTDOTEQ   // ..= (inclusive range)
	AT         // @ (decorator marker)
	HASH       // # (no meaning of its own: `#!` starts a script's first line; any other `#` is an error)
	CARET      // ^ (reserved; not an expression prefix)
	BIT_AND    // &&& (bitwise and)
	BIT_OR     // ||| (bitwise or)
	BIT_XOR    // ^^^ (bitwise exclusive or)
	BIT_NOT    // ~~~ (prefix bitwise not)
	SHL        // <<< (shift left); `>>>` is three adjacent GTs, which the parser joins

	// Comparison
	EQEQ   // ==
	BANGEQ // !=
	LT     // <
	GT     // >
	LTEQ   // <=
	GTEQ   // >=

	// Keywords
	AND
	OR
	NOT // not (prefix logical not)
	IS  // is (pattern test: `x is Some(_)`)
	IN  // in (membership test: `x in xs`)
	IF
	ELSE
	FN
	RETURN
	CASE
	WHEN
	TYPE
	STRUCT
	ENUM
	TYPEALIAS
	SUBTYPE
	BREAK
	CONTINUE
	IT
	UNDERSCORE
	PLACEHOLDER // &1, &2, ...: a parameter of the capture around it
	CAPTURE     // `&` before a capture's body: `&f(&1)`, `&(&1 > 2)`, `&Point{x: &1}`
	INTERFACE   // Interface
	IMPL        // impl
	AS          // as
	FOR         // for
	IMPORT      // import
	EXTERN      // extern
	HOST        // host
	EXPORT      // export — marks a top-level function a host calls by name
	PUB         // pub — inline visibility modifier on declarations
	ONCE        // once — file-level immutable, lazy on first access
	OPAQUE      // opaque — hides a pub type's representation from other files
	WHERE       // where — method-level interface-bound clause on interface default methods
	WITH        // with — scoped binding statement introducer
	DEFER       // defer — block-scoped cleanup statement
	TEST        // test — executable test case declaration
	ASSERT      // assert — assertion statement
	REFUTE      // refute — negated assertion statement
	DBG         // dbg — debug-print expression and return its value
	UNREACHABLE // unreachable — a claim the program never reaches this point; traps when it does
	SELF        // self — keyword for the implementing type in interface signatures and for import self-markers
	THEN        // then — pipe stage that applies a lambda to the piped value
	TAP         // tap — pipe stage that runs a Unit lambda on the piped value and passes it on
	END         // end — closes a body opened by a header line
	BEGIN       // begin — opens a block expression, closed by `end`
	DOC_COMMENT // /// doc comment text
	COMMENT     // // line comment
	TEST_PROMPT // //! attached test line prompt
	BLANK_LINE  // a blank line between statements

	// Delimiters
	LBRACE   // {
	RBRACE   // }
	LPAREN   // (
	RPAREN   // )
	LBRACKET // [
	RBRACKET // ]

	// String interpolation parts (single-line `"..."` form)
	STRING_START   // opening portion of interpolated string
	STRING_PART    // middle portion between interpolations
	STRING_END     // closing portion of interpolated string
	STRING_LITERAL // string with no interpolation

	// Triple-quoted string variants (`"""..."""` form).
	//
	// These are distinct token kinds — not a flag on the single-line
	// kinds — because the source-form distinction (single-line vs
	// triple-quoted) is what the formatter needs to round-trip
	// triple-quoted literals as triple-quoted, rather than collapsing
	// them to `\n`-escaped single-line form. Putting the discriminator in
	// the kind keeps it where token-shape information belongs.
	TRIPLE_STRING_LITERAL // triple-quoted string with no interpolation
	TRIPLE_STRING_START   // opening portion of interpolated triple-quoted
	TRIPLE_STRING_PART    // middle portion between interpolations
	TRIPLE_STRING_END     // closing portion of interpolated triple-quoted

	// Raw string variants (backtick forms).
	//
	// Raw strings disable `${...}` interpolation parsing and the `\${`
	// escape — the body is verbatim text. Same rationale as the
	// triple-quoted family: the discriminator lives in the kind, not as
	// a flag on the shared Token struct, so the formatter can round-trip
	// the source form. Raw strings can never have interpolation slots,
	// so there is no RAW_STRING_START/PART/END family.
	RAW_STRING_LITERAL        // `raw single-line`
	RAW_TRIPLE_STRING_LITERAL // multi-line `raw`

	// Tagged string variants (`<tag>"..."`, `<tag>"""..."""`, and
	// `<tag>`raw`` forms). The tag is a snake_case identifier
	// immediately adjacent to the string opener (no whitespace
	// in-between). The tag name itself is carried on the Token's Tag
	// field; the kind discriminates the *shape* (single-line vs triple
	// vs raw) so the formatter and parser don't need to peek at adjacent
	// tokens to know what they're looking at.
	//
	// For interpolated tagged forms, only the START token carries the
	// tagged kind (and the Tag string); subsequent PART/END tokens reuse
	// the existing STRING_PART/STRING_END (or TRIPLE_STRING_PART/
	// TRIPLE_STRING_END) kinds — they're shape-identical to untagged.
	// Raw-tagged forms can never have interpolation slots, so they only
	// have a literal kind.
	TAGGED_STRING_LITERAL            // sql"SELECT 1" (no interpolation)
	TAGGED_STRING_START              // sql"id = ${id}" (opener of interpolated)
	TAGGED_TRIPLE_STRING_LITERAL     // sql"""..."""   (no interpolation)
	TAGGED_TRIPLE_STRING_START       // sql"""... ${x} ..."""
	RAW_TAGGED_STRING_LITERAL        // Regex`\d+`
	RAW_TAGGED_TRIPLE_STRING_LITERAL // Bash`...`

	// CODEPOINT_LITERAL is an ASCII codepoint literal, `'a'` or `'\n'`. Its
	// Lexeme is the body between the quotes exactly as written, escapes
	// undecoded, so the formatter can reproduce the spelling;
	// strlit.DecodeCodepoint gives the value. The lexer emits it only for a
	// body that decodes to one ASCII codepoint.
	CODEPOINT_LITERAL
)

var tokenNames = [...]string{
	ILLEGAL:                          "ILLEGAL",
	EOF:                              "EOF",
	NEWLINE:                          "NEWLINE",
	SEMICOLON:                        "SEMICOLON",
	INT:                              "INT",
	FLOAT:                            "FLOAT",
	DECIMAL:                          "DECIMAL",
	STRING:                           "STRING",
	IDENT:                            "IDENT",
	TYPE_IDENT:                       "TYPE_IDENT",
	PATH:                             "PATH",
	PLUS:                             "PLUS",
	MINUS:                            "MINUS",
	STAR:                             "STAR",
	SLASH:                            "SLASH",
	PERCENT:                          "PERCENT",
	BANG:                             "BANG",
	QUESTION:                         "QUESTION",
	EQ:                               "EQ",
	DOT:                              "DOT",
	COMMA:                            "COMMA",
	COLON:                            "COLON",
	COLONCOLON:                       "COLONCOLON",
	ARROW:                            "ARROW",
	PIPE:                             "PIPE",
	FAT_ARROW:                        "FAT_ARROW",
	BAR:                              "BAR",
	DOTDOT:                           "DOTDOT",
	DOTDOTEQ:                         "DOTDOTEQ",
	AT:                               "AT",
	HASH:                             "HASH",
	CARET:                            "CARET",
	BIT_AND:                          "BIT_AND",
	BIT_OR:                           "BIT_OR",
	BIT_XOR:                          "BIT_XOR",
	BIT_NOT:                          "BIT_NOT",
	SHL:                              "SHL",
	EQEQ:                             "EQEQ",
	BANGEQ:                           "BANGEQ",
	LT:                               "LT",
	GT:                               "GT",
	LTEQ:                             "LTEQ",
	GTEQ:                             "GTEQ",
	AND:                              "AND",
	OR:                               "OR",
	NOT:                              "NOT",
	IS:                               "IS",
	IN:                               "IN",
	IF:                               "IF",
	ELSE:                             "ELSE",
	FN:                               "FN",
	RETURN:                           "RETURN",
	CASE:                             "CASE",
	WHEN:                             "WHEN",
	TYPE:                             "TYPE",
	STRUCT:                           "STRUCT",
	ENUM:                             "ENUM",
	TYPEALIAS:                        "TYPEALIAS",
	SUBTYPE:                          "SUBTYPE",
	BREAK:                            "BREAK",
	CONTINUE:                         "CONTINUE",
	IT:                               "IT",
	UNDERSCORE:                       "UNDERSCORE",
	PLACEHOLDER:                      "PLACEHOLDER",
	CAPTURE:                          "CAPTURE",
	INTERFACE:                        "INTERFACE",
	IMPL:                             "IMPL",
	AS:                               "AS",
	FOR:                              "FOR",
	IMPORT:                           "IMPORT",
	EXTERN:                           "EXTERN",
	HOST:                             "HOST",
	EXPORT:                           "EXPORT",
	PUB:                              "PUB",
	ONCE:                             "ONCE",
	OPAQUE:                           "OPAQUE",
	WHERE:                            "WHERE",
	WITH:                             "WITH",
	DEFER:                            "DEFER",
	TEST:                             "TEST",
	ASSERT:                           "ASSERT",
	REFUTE:                           "REFUTE",
	DBG:                              "DBG",
	UNREACHABLE:                      "UNREACHABLE",
	SELF:                             "SELF",
	THEN:                             "THEN",
	TAP:                              "TAP",
	END:                              "END",
	BEGIN:                            "BEGIN",
	DOC_COMMENT:                      "DOC_COMMENT",
	COMMENT:                          "COMMENT",
	TEST_PROMPT:                      "TEST_PROMPT",
	BLANK_LINE:                       "BLANK_LINE",
	LBRACE:                           "LBRACE",
	RBRACE:                           "RBRACE",
	LPAREN:                           "LPAREN",
	RPAREN:                           "RPAREN",
	LBRACKET:                         "LBRACKET",
	RBRACKET:                         "RBRACKET",
	STRING_START:                     "STRING_START",
	STRING_PART:                      "STRING_PART",
	STRING_END:                       "STRING_END",
	STRING_LITERAL:                   "STRING_LITERAL",
	TRIPLE_STRING_LITERAL:            "TRIPLE_STRING_LITERAL",
	TRIPLE_STRING_START:              "TRIPLE_STRING_START",
	TRIPLE_STRING_PART:               "TRIPLE_STRING_PART",
	TRIPLE_STRING_END:                "TRIPLE_STRING_END",
	RAW_STRING_LITERAL:               "RAW_STRING_LITERAL",
	RAW_TRIPLE_STRING_LITERAL:        "RAW_TRIPLE_STRING_LITERAL",
	TAGGED_STRING_LITERAL:            "TAGGED_STRING_LITERAL",
	TAGGED_STRING_START:              "TAGGED_STRING_START",
	TAGGED_TRIPLE_STRING_LITERAL:     "TAGGED_TRIPLE_STRING_LITERAL",
	TAGGED_TRIPLE_STRING_START:       "TAGGED_TRIPLE_STRING_START",
	RAW_TAGGED_STRING_LITERAL:        "RAW_TAGGED_STRING_LITERAL",
	RAW_TAGGED_TRIPLE_STRING_LITERAL: "RAW_TAGGED_TRIPLE_STRING_LITERAL",
	CODEPOINT_LITERAL:                "CODEPOINT_LITERAL",
}

// String returns the name of the token type.
func (t TokenType) String() string {
	if int(t) >= 0 && int(t) < len(tokenNames) {
		return tokenNames[t]
	}
	return "UNKNOWN"
}

// Token represents a single lexical token.
//
// The single-line vs triple-quoted vs raw distinction for string tokens
// is carried in the Type — STRING_LITERAL/STRING_START/STRING_PART/
// STRING_END for `"..."`, TRIPLE_STRING_LITERAL/TRIPLE_STRING_START/
// TRIPLE_STRING_PART/TRIPLE_STRING_END for `"""..."""`, and
// RAW_STRING_LITERAL / RAW_TRIPLE_STRING_LITERAL for raw backtick forms
// (which never have interpolation parts, since
// raw bodies are verbatim text). There is no separate flag.
//
// Tag is populated only on the tagged-string token kinds
// (TAGGED_STRING_LITERAL / TAGGED_STRING_START /
// TAGGED_TRIPLE_STRING_LITERAL / TAGGED_TRIPLE_STRING_START /
// RAW_TAGGED_STRING_LITERAL / RAW_TAGGED_TRIPLE_STRING_LITERAL) and
// holds the snake_case tag identifier (e.g. `sql`, `regex`, `bash`).
// Empty on every other token kind. Tag is metadata on the kind, not a
// shape discriminator — the kind already says "this is a tagged string
// of shape X"; Tag just adds "and the tag name is Y".
//
// Problem is set only on an ILLEGAL token whose lexer diagnosis is a
// complete message (a malformed codepoint literal); the parser reports it
// verbatim instead of an "unexpected" error naming the token.
//
// EndCol is one past the source text of the last token a lexer step produced
// (a string literal's closing quote, which its Lexeme leaves out), on line
// EndLine when that is set and Line otherwise. Zero when unknown; then the
// token ends len(Lexeme) bytes after Col.
//
// Indent is how many bytes of indentation a multi-line raw literal's body
// lines lost to the indentation rule, so that a byte of Lexeme can be placed
// back in the source; zero for every other token.
type Token struct {
	Type    TokenType
	Lexeme  string
	Tag     string
	Problem string
	Line    int
	Col     int
	EndLine int
	EndCol  int
	Indent  int
	// Dollars are the `$name`s in the text of a quoted or triple-quoted
	// string token without a tag, in source order. Nil for every other
	// token.
	Dollars []DollarRef
	// Source is a one-line quoted string as written, quotes included, on
	// its opening token (the literal, or the START of an interpolated
	// one), when a text of it holds a DollarRef. Empty otherwise.
	Source string
}

// DollarRef is a `$name` written in a string's text: a `$`, at Line and
// Col, and the identifier right after it. The lexer records one where the
// `$` follows no `$` and no `{`, nor, in a triple-quoted string, a
// backslash: `$$name`, MessageFormat's `{$name}` and `\$name` are text
// their writer meant. A `$` an escape writes (`\u{24}`) is none. Nomi
// interpolates with `${name}`, so the name is text, which the checker
// warns about when it names a value in scope.
type DollarRef struct {
	Name string
	Line int
	Col  int
}

// CaptureBodyProblem is the error for `&` against something that is no
// capture's body (spec §7, *Captures*). The lexer reports it when the
// character after `&` starts no body, and the parser when the operand
// after `&` is none.
const CaptureBodyProblem = "a capture is `&` and a call, a parenthesized expression or a literal, as in `&f(&1)` or `&(&1 > 2)`"
