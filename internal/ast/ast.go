package ast

import (
	"math/big"
	"sort"
	"strconv"
	"strings"
	"unicode"
)

// IsPublic returns true if the name starts with an uppercase letter (Go-style visibility).
func IsPublic(name string) bool {
	if len(name) == 0 {
		return false
	}
	return unicode.IsUpper(rune(name[0]))
}

// IsDiscardName reports whether a binding-position name intentionally discards
// its value instead of entering scope. `_` is the shortest form; `_name` is a
// human-readable discard label. Double-underscore names are reserved for
// runtime/compiler internals and remain ordinary bindings.
func IsDiscardName(name string) bool {
	return name == "_" || (len(name) > 1 && name[0] == '_' && name[1] != '_')
}

// Node is the interface implemented by all AST nodes.
type Node interface {
	NodeType() string
	LineNum() int
}

// TriviaKind distinguishes comment trivia from blank-line trivia.
type TriviaKind int

const (
	TriviaComment TriviaKind = iota
	TriviaBlankLine
)

// Trivia is a non-semantic token (comment or blank line) preserved
// for source-faithful formatting. Position fields match the source token.
type Trivia struct {
	Kind TriviaKind
	Text string // raw lexeme, e.g. "// a note". Empty for BlankLine.
	Line int
	Col  int
}

// TriviaCarrier is embedded in every AST node to provide uniform trivia access.
type TriviaCarrier struct {
	Leading  []Trivia
	Trailing []Trivia
	// DanglingBefore and DanglingAfter hold comments the parser found where
	// the tree keeps no trivia, such as after a parameter list's `(` or a
	// tuple's last element: parser.ParseFile gives each to the node nearest
	// it (attachDangling), before the node it precedes or after the one it
	// follows. The formatter writes them at the end of the line the node
	// starts or ends on.
	DanglingBefore []Trivia
	DanglingAfter  []Trivia
	// ItemComments holds the comments around this node as an item of a
	// comma-separated list (an argument, element, pattern or type
	// argument), and the comments of the parentheses that group it as a
	// pattern. Nil when it has none.
	ItemComments *ItemComments
}

// ItemComments holds the comments around one item of a bracketed,
// comma-separated list: a call's arguments, a collection literal's
// elements, a parameter or type parameter list, a pattern's elements, a
// type's arguments. Before are on their own lines above the item (a comment
// after the opening bracket goes there too), Trailing ends the item's line
// after its comma, and After are on their own lines below the last item,
// before the closing bracket. The formatter writes a list holding any of
// them one item per line.
type ItemComments struct {
	Before   []Trivia
	Trailing []Trivia
	After    []Trivia
	// Parens are the comments written inside parentheses that only group
	// the item, a pattern, in source order: `(` then `// why` then
	// `Some(n))`, around a `case` arm's pattern as around a tuple's
	// element or a parameter's name. The tree has no node for those
	// parentheses, which mean nothing, and records them nowhere else. The
	// formatter drops them and writes these comments above the line the
	// pattern's construct starts on. A pattern that is no list's item
	// holds them here too. The comments of parentheses whose pattern left
	// no node (an `or` pattern read into the one around it) are on the
	// node that took its place.
	Parens []Trivia
}

// Empty reports whether c holds no comment as its list's item: none above
// it, ending its line or below it. Parens are not the list's.
func (c *ItemComments) Empty() bool {
	return c == nil || len(c.Before) == 0 && len(c.Trailing) == 0 && len(c.After) == 0
}

// HasItemComments is implemented by every node that embeds TriviaCarrier.
type HasItemComments interface {
	GetItemComments() *ItemComments
	SetItemComments(*ItemComments)
}

func (t *TriviaCarrier) GetItemComments() *ItemComments  { return t.ItemComments }
func (t *TriviaCarrier) SetItemComments(c *ItemComments) { t.ItemComments = c }

func (t *TriviaCarrier) GetDanglingBefore() []Trivia { return t.DanglingBefore }
func (t *TriviaCarrier) GetDanglingAfter() []Trivia  { return t.DanglingAfter }
func (t *TriviaCarrier) AddDanglingBefore(x Trivia)  { t.DanglingBefore = append(t.DanglingBefore, x) }
func (t *TriviaCarrier) AddDanglingAfter(x Trivia)   { t.DanglingAfter = append(t.DanglingAfter, x) }

// HasDangling is implemented by every node that embeds TriviaCarrier.
type HasDangling interface {
	GetDanglingBefore() []Trivia
	GetDanglingAfter() []Trivia
	AddDanglingBefore(Trivia)
	AddDanglingAfter(Trivia)
}

func (t *TriviaCarrier) GetLeading() []Trivia  { return t.Leading }
func (t *TriviaCarrier) GetTrailing() []Trivia { return t.Trailing }
func (t *TriviaCarrier) AddLeading(x Trivia)   { t.Leading = append(t.Leading, x) }
func (t *TriviaCarrier) AddTrailing(x Trivia)  { t.Trailing = append(t.Trailing, x) }
func (t *TriviaCarrier) SetLeading(x []Trivia) { t.Leading = x }

// Span is a node's source extent: its first token through one past its
// last, as 1-based lines and byte columns. A leading doc comment, `//!`
// attached test or trailing comment lies outside it. An expression's span
// starts at its first token even when its Line/Col name an operator (a
// Binary's operator, a Call's `(`). Zero on a node the parser did not
// build, and on an identifier the parser built as part of another node (a
// field name, a qualified member).
type Span struct {
	StartLine int
	StartCol  int
	EndLine   int
	EndCol    int
}

// IsZero reports whether the parser recorded no extent.
func (s Span) IsZero() bool { return s.EndLine == 0 }

// SpanCarrier is embedded in every node the parser builds from source:
// declarations and their members, statements, expressions, patterns and
// type expressions. It records the node's extent.
type SpanCarrier struct {
	Span Span
}

func (c *SpanCarrier) GetSpan() Span  { return c.Span }
func (c *SpanCarrier) SetSpan(s Span) { c.Span = s }

// HasSpan is implemented by the nodes that carry a Span.
type HasSpan interface {
	GetSpan() Span
	SetSpan(Span)
}

// HasTrivia is implemented by all AST nodes that carry leading/trailing trivia.
type HasTrivia interface {
	GetLeading() []Trivia
	GetTrailing() []Trivia
	AddLeading(Trivia)
	AddTrailing(Trivia)
}

// ---------------------------------------------------------------------------
// String interpolation parts
// ---------------------------------------------------------------------------

// StringPart is a piece of an interpolated string.
type StringPart interface {
	stringPart()
}

// StringText is a literal text segment inside an interpolated string.
// Dollars are the `$name`s it writes (DollarRef).
type StringText struct {
	Value   string
	Dollars []DollarRef
}

// DollarRef is a `$name` written in the text of a quoted or triple-quoted
// string without a tag, as the lexer recorded it (token.DollarRef): the
// name and the position of its `$`. The name is text; the checker warns
// when it names a value in scope.
type DollarRef struct {
	Name string
	Line int
	Col  int
}

func (StringText) stringPart() {}

// StringExpr is an expression segment inside an interpolated string.
type StringExpr struct {
	Expr Node
}

func (StringExpr) stringPart() {}

// ---------------------------------------------------------------------------
// Type expressions — structured representation of type annotations
// ---------------------------------------------------------------------------

// TypeExpr is a type annotation node with source position.
type TypeExpr interface {
	Node
	typeExpr() // marker method
	// TypeString returns the string representation.
	TypeString() string
}

// SimpleType is a named type like Int, String, or Bool.
type SimpleType struct {
	TriviaCarrier
	SpanCarrier
	Name string
	Line int
	Col  int
}

func (*SimpleType) NodeType() string     { return "SimpleType" }
func (n *SimpleType) LineNum() int       { return n.Line }
func (*SimpleType) typeExpr()            {}
func (n *SimpleType) TypeString() string { return n.Name }

// QualifiedType is a module-qualified type like io.Reader or io.List<Int>.
// Module holds the qualifier ("io") with position; Member is the resolved type part.
//
// A qualifier written as a path (`db::schema.Post`) keeps its
// spelling in Module (`db::schema`, or `db::schema.Shape` with an owner) and
// its segments, each at its own position, in Path. Path is nil when the
// qualifier starts with a plain name.
type QualifiedType struct {
	TriviaCarrier
	SpanCarrier
	Module     string
	ModuleLine int
	ModuleCol  int
	Path       []PathSegment
	Member     TypeExpr // SimpleType or GenericType for the member part
}

func (*QualifiedType) NodeType() string     { return "QualifiedType" }
func (n *QualifiedType) LineNum() int       { return n.ModuleLine }
func (*QualifiedType) typeExpr()            {}
func (n *QualifiedType) TypeString() string { return n.Module + "." + n.Member.TypeString() }

// GenericType is a parameterized type like List<Int> or Map<String, Int>.
type GenericType struct {
	TriviaCarrier
	SpanCarrier
	Name   string
	Params []TypeExpr
	Line   int
	Col    int
}

func (*GenericType) NodeType() string { return "GenericType" }
func (n *GenericType) LineNum() int   { return n.Line }
func (*GenericType) typeExpr()        {}
func (n *GenericType) TypeString() string {
	s := n.Name + "<"
	for i, p := range n.Params {
		if i > 0 {
			s += ", "
		}
		s += p.TypeString()
	}
	return s + ">"
}

// FuncType is a function type like (Int, String) -> Bool.
type FuncType struct {
	TriviaCarrier
	SpanCarrier
	Params []TypeExpr
	Return TypeExpr // nil for tuple types like (Int, String)
	// EndTrivia holds the comments in a parameter list with no parameter,
	// `( // why` then `) -> R`. A parameter's own comments are its
	// ItemComments.
	EndTrivia []Trivia
	Line      int
	Col       int
}

func (*FuncType) NodeType() string { return "FuncType" }
func (n *FuncType) LineNum() int   { return n.Line }
func (*FuncType) typeExpr()        {}
func (n *FuncType) TypeString() string {
	s := "("
	for i, p := range n.Params {
		if i > 0 {
			s += ", "
		}
		s += p.TypeString()
	}
	s += ")"
	if n.Return != nil {
		s += " -> " + n.Return.TypeString()
	}
	return s
}

// ConjunctionType is an interface conjunction in a value type's position,
// `Priced and Costed`: a value of any type that implements every member.
// Members are as written, two or more. A `where` bound and a `typealias
// Name A and B` keep their own lists and never hold one.
type ConjunctionType struct {
	TriviaCarrier
	SpanCarrier
	Members []TypeExpr
	Line    int
	Col     int
}

func (*ConjunctionType) NodeType() string { return "ConjunctionType" }
func (n *ConjunctionType) LineNum() int   { return n.Line }
func (*ConjunctionType) typeExpr()        {}
func (n *ConjunctionType) TypeString() string {
	s := ""
	for i, m := range n.Members {
		if i > 0 {
			s += " and "
		}
		s += m.TypeString()
	}
	return s
}

// SelfType represents the self keyword used in type position inside interface signatures.
type SelfType struct {
	TriviaCarrier
	SpanCarrier
	Line int
	Col  int
}

func (*SelfType) NodeType() string     { return "SelfType" }
func (n *SelfType) LineNum() int       { return n.Line }
func (*SelfType) typeExpr()            {}
func (n *SelfType) TypeString() string { return "self" }

// SubtypeBaseType is the type a subtype's values are built from, in
// the `option_from` the front end generates for it (spec §4
// *Subtypes*): the base at the end of a distinct subtype's chain
// of parents (`Float` for `PositiveFloat`), or the record of a struct
// subtype's fields. No source writes one: the declaring file may not
// import the base's name.
type SubtypeBaseType struct {
	TriviaCarrier
	SpanCarrier
	// Subtype is the subtype's name in its declaring file.
	Subtype string
	// Params are a generic subtype's type arguments, the generated
	// function's own type parameters: the base of `NonEmptyList<T>`.
	// Empty for a subtype that is not generic.
	Params []TypeExpr
	Line   int
	Col    int
}

func (*SubtypeBaseType) NodeType() string     { return "SubtypeBaseType" }
func (n *SubtypeBaseType) LineNum() int       { return n.Line }
func (*SubtypeBaseType) typeExpr()            {}
func (n *SubtypeBaseType) TypeString() string { return "base(" + n.Subtype + ")" }

// AnonStructType is an anonymous struct type expression like
// `{name: String, age: Int}`. It can appear in any type-expression slot
// (function parameter type, struct field type, tuple element type, generic
// type argument, …) but not as the bare RHS of a top-level `type Foo`
// declaration — that form is reserved for the `struct` keyword. The
// analyzer maps this to `*analysis.AnonStructType`, which already
// impl structural equality.
//
// Field names follow the snake_case rule, validated by §2 naming
// conventions during analysis. Field types resolve recursively under the
// current type-param scope. Defaults are not allowed in type position
// (defaults are runtime concepts attached to nominal struct
// declarations); the parser rejects `=` after the type.
type AnonStructType struct {
	TriviaCarrier
	SpanCarrier
	Fields []StructField // Default left nil for every field
	// EndTrivia holds comments / blank-line trivia that sit between the
	// last field and the closing `}`. Captured by the parser so
	// `nomi fmt -w` preserves trailing in-body comments. Without this slot
	// the trivia has nowhere to live — TriviaCarrier.Trailing is reserved
	// for same-line trailing comments on the construct itself.
	EndTrivia []Trivia
	Line      int
	Col       int
}

func (*AnonStructType) NodeType() string { return "AnonStructType" }
func (n *AnonStructType) LineNum() int   { return n.Line }
func (*AnonStructType) typeExpr()        {}
func (n *AnonStructType) TypeString() string {
	s := "{"
	for i, f := range n.Fields {
		if i > 0 {
			s += ", "
		}
		s += f.Name + ": " + f.TypeAnnotation.TypeString()
	}
	return s + "}"
}

// DotVariantType is the TypeExpr produced by the leading-dot variant shorthand
// in TypeName positions of literal-attach forms and patterns. Examples:
//
//	StructLit{TypeName: &DotVariantType{Name: "Rect"}}  // .Rect{w: 4.0}
//	MapLit{TypeName: &DotVariantType{Name: "Obj"}}      // .Obj{"k" => v}
//	ListLit{TypeName: &DotVariantType{Name: "Arr"}}     // .Arr[1, 2, 3]
//	StructPattern{TypeName: &DotVariantType{Name: ...}} // case x { .Rect{...} -> ... }
//
// The analyzer treats this TypeExpr as "resolve via expected type at this
// position": at any expression / pattern position whose expected type is
// some enum E, it resolves to E's variant whose name matches Name. No
// expected enum context yields a "no expected type" diagnostic.
//
// Distinct from SimpleType in that it carries no scope-lookup semantics —
// it always resolves contextually, never via name lookup in the surrounding
// scope.
type DotVariantType struct {
	TriviaCarrier
	SpanCarrier
	Name string // variant name (e.g. "Red", "Obj", "Rect")
	Line int    // position of the leading `.`
	Col  int
	// ResolvedEnum is populated by the analyzer once context determines
	// which enum the leading dot resolves against — `Color` for `.Red`
	// in a `Color`-expecting position, etc. The IR builder reads this to
	// construct the right variant without re-deriving the expected-type
	// context. Empty when analysis hasn't fired or when the resolution
	// failed (in which case the analyzer emitted a diagnostic).
	ResolvedEnum string
}

func (*DotVariantType) NodeType() string     { return "DotVariantType" }
func (n *DotVariantType) LineNum() int       { return n.Line }
func (*DotVariantType) typeExpr()            {}
func (n *DotVariantType) TypeString() string { return "." + n.Name }

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

type IntLit struct {
	TriviaCarrier
	SpanCarrier
	// Value is the literal's value when it fits int64. Big is its value
	// when it does not, and nil otherwise: an Int literal may be any size.
	Value int64
	Big   *big.Int
	// Lexeme is the original source text of the literal (e.g. "1_000_000",
	// "0xFF"), preserved so the formatter can emit it back verbatim instead
	// of normalizing every literal to plain base-10. Empty for literals
	// synthesized outside the parser.
	Lexeme string
	Line   int
	Col    int
}

func (*IntLit) NodeType() string { return "IntLit" }
func (n *IntLit) LineNum() int   { return n.Line }

// Exact is the literal's value at any size, as a fresh *big.Int.
func (n *IntLit) Exact() *big.Int {
	if n.Big != nil {
		return new(big.Int).Set(n.Big)
	}
	return big.NewInt(n.Value)
}

// Float is the literal's value as a Float, and whether that Float is the
// value exactly: every whole number up to 2^53 is, and only some past it.
func (n *IntLit) Float() (float64, bool) {
	f, acc := new(big.Float).SetInt(n.Exact()).Float64()
	return f, acc == big.Exact
}

// Decimal is the literal's value in base 10, whatever base it was written
// in.
func (n *IntLit) Decimal() string {
	if n.Big != nil {
		return n.Big.String()
	}
	return big.NewInt(n.Value).String()
}

// Negated is the literal -n: the value negated, the lexeme with a `-` in
// front. The negation of 9223372036854775808 is math.MinInt64, an int64.
func (n *IntLit) Negated(line, col int) *IntLit {
	out := &IntLit{Lexeme: "-" + n.Lexeme, Line: line, Col: col}
	v := new(big.Int).Neg(n.Exact())
	if v.IsInt64() {
		out.Value = v.Int64()
	} else {
		out.Big = v
	}
	return out
}

type FloatLit struct {
	TriviaCarrier
	SpanCarrier
	Value float64
	// Lexeme is the original source text of the literal (e.g. "1_000.123_456",
	// "1.0e10"), preserved so the formatter can round-trip it. Empty for
	// literals synthesized outside the parser.
	Lexeme string
	Line   int
	Col    int
}

func (*FloatLit) NodeType() string { return "FloatLit" }
func (n *FloatLit) LineNum() int   { return n.Line }

// DecimalLit is a `1.50d`-style exact base-10 literal. Unlike FloatLit it does
// NOT carry a parsed numeric value: a Float would lose precision/scale, so the
// full source text (including the trailing `d`) is preserved in Lexeme and
// parsed lazily by rt.ParseDecimalLexeme.
// Scale is significant — "1.50d" and "1.5d" are equal values but display
// differently — so round-tripping the lexeme is what keeps that fidelity.
type DecimalLit struct {
	TriviaCarrier
	SpanCarrier
	// Lexeme is the original source text incl. the trailing `d`
	// (e.g. "1.50d", "1_000.00d", "5d"). Always non-empty for parser-produced
	// nodes; rt.ParseDecimalLexeme strips the suffix and parses the rest.
	Lexeme string
	Line   int
	Col    int
}

func (*DecimalLit) NodeType() string { return "DecimalLit" }
func (n *DecimalLit) LineNum() int   { return n.Line }

// PercentLit is a percent literal, `250%`: the number written before the
// `%` divided by 100, exactly. It is a Decimal, and a Float where one is
// expected (internal/analysis's number_literal.go).
type PercentLit struct {
	TriviaCarrier
	SpanCarrier
	// Lexeme is the source text with its `%` ("250%", "12.5%", "1_000%"),
	// and a `-` in front when a pattern negates it.
	Lexeme string
	Line   int
	Col    int
}

func (*PercentLit) NodeType() string { return "PercentLit" }
func (n *PercentLit) LineNum() int   { return n.Line }

// Decimal is the literal's value in base 10, with two more places than the
// number before the `%` has, for the division by 100: `250%` is "2.50",
// `12.5%` is "0.125" and `5%` is "0.05".
func (n *PercentLit) Decimal() string {
	text := strings.ReplaceAll(strings.TrimSuffix(n.Lexeme, "%"), "_", "")
	sign := ""
	if rest, ok := strings.CutPrefix(text, "-"); ok {
		sign, text = "-", rest
	}
	whole, frac, _ := strings.Cut(text, ".")
	digits, scale := whole+frac, len(frac)+2
	if len(digits) <= scale {
		digits = strings.Repeat("0", scale+1-len(digits)) + digits
	}
	whole = strings.TrimLeft(digits[:len(digits)-scale], "0")
	if whole == "" {
		whole = "0"
	}
	return sign + whole + "." + digits[len(digits)-scale:]
}

// Float is the literal's value as the Float nearest it, read from its
// exact base-10 value (Decimal), so `10%` is the Float nearest 0.1.
func (n *PercentLit) Float() float64 {
	f, _ := strconv.ParseFloat(n.Decimal(), 64)
	return f
}

// CodepointLit is an ASCII codepoint literal, `'a'` or `'\n'`, of type
// `Codepoint`. Value is the codepoint (0..=0x7F); Lexeme is the body between
// the quotes as written, escapes undecoded, so the formatter reproduces the
// spelling.
type CodepointLit struct {
	TriviaCarrier
	SpanCarrier
	Value  rune
	Lexeme string
	Line   int
	Col    int
}

func (*CodepointLit) NodeType() string { return "CodepointLit" }
func (n *CodepointLit) LineNum() int   { return n.Line }

// StringLit is a non-interpolated string literal.
//
// Triple distinguishes the source form: true when the literal was
// written as `"""..."""` (multi-line, no escape processing), false for
// the single-line `"..."` form. Both decode into the same Value (escapes
// processed for single-line, indent stripped for triple). The formatter
// uses this flag to round-trip the source form, rather than collapsing
// triple-quoted strings to `\n`-escaped single-line output.
//
// Raw distinguishes backtick raw forms from the regular forms. In raw form
// the lexer does no escape processing, no `${...}` interpolation parsing, and
// no `\${` escape — the body is verbatim text. Because raw bodies can never have
// interpolation slots, the raw form is always represented as a
// StringLit (never a StringInterp). The flag is source-form metadata
// for round-trip preservation only; runtime semantics are identical to
// a non-raw StringLit with the same Value.
type StringLit struct {
	TriviaCarrier
	SpanCarrier
	Value  string
	Triple bool
	Raw    bool
	Line   int
	Col    int
	// EndLine and EndCol are the last character of a triple-quoted
	// literal's closing `"""`, and zero for every other form. The value's
	// last line is the source line above EndLine.
	EndLine int
	EndCol  int
	// Dollars are the `$name`s the text writes (DollarRef), and Source the
	// literal as written, quotes included, when it is a one-line literal
	// with one: what a warning about them shows rewritten.
	Dollars []DollarRef
	Source  string
}

func (*StringLit) NodeType() string { return "StringLit" }
func (n *StringLit) LineNum() int   { return n.Line }

// StringInterp is an interpolated string literal. See StringLit.Triple
// for the meaning of Triple.
type StringInterp struct {
	TriviaCarrier
	SpanCarrier
	Parts  []StringPart
	Triple bool
	Line   int
	Col    int
	// EndLine and EndCol are StringLit's: the closing `"""` of a
	// triple-quoted literal, and zero otherwise.
	EndLine int
	EndCol  int
	// Source is StringLit's: a one-line literal as written, when one of
	// its text parts holds a DollarRef.
	Source string
}

func (*StringInterp) NodeType() string { return "StringInterp" }
func (n *StringInterp) LineNum() int   { return n.Line }

// TaggedString is a tagged string literal: a PascalCase type identifier
// immediately adjacent (no whitespace) to a string opener — for example
// `Sql"SELECT 1"`, a raw Regex backtick literal, or `Bash"""..."""`.
// Tag carries the identifier, Raw and Triple carry the source-form metadata,
// and Parts holds the body in the same
// Static/Dynamic interleave shape that StringInterp uses.
//
// For non-interpolated forms (regular tagged with no `${...}`, or any
// raw-tagged form, since raw bodies never interpolate) Parts is a
// single StringText. For interpolated tagged forms Parts alternates
// StringText and StringExpr just like StringInterp.
//
// `Tag"…"` desugars to `Tag.from_fragments([...])` (spec §18, *Typed
// literals*); the checker's checkTaggedString types it and the IR
// builder lowers it to that call.
type TaggedString struct {
	TriviaCarrier
	SpanCarrier
	Tag    string
	Raw    bool
	Triple bool
	Parts  []StringPart
	Line   int
	Col    int
	// BodyCol is the source column a body line of a triple-quoted literal
	// starts at once its indentation is stripped; 0 for a one-line form.
	BodyCol int

	// expansion is the ordinary expression an `Html` literal stands for
	// (spec §18 *HTML templates*), set by the analysis that reads the
	// template, or nil. Unexported, so a walk of the tree visits the slot
	// expressions once, under Parts.
	expansion Node
	// template marks a literal whose tag is std/html's Html.
	template bool
}

func (*TaggedString) NodeType() string { return "TaggedString" }
func (n *TaggedString) LineNum() int   { return n.Line }

// Fixed reports whether n has no `${...}` slot, so its handler's input is
// the same text every time: a backtick body always, and a quoted one without
// slots. Such a literal is checked at compile time (spec §18 *A literal
// without slots is checked at compile time*).
func (n *TaggedString) Fixed() bool {
	for _, p := range n.Parts {
		if _, ok := p.(StringExpr); ok {
			return false
		}
	}
	return true
}

// SetTemplate marks n as an `Html` template and gives it the expression it
// expands into, nil when its template has errors.
func (n *TaggedString) SetTemplate(expansion Node) { n.template, n.expansion = true, expansion }

// Template reports whether n is an `Html` template, and the expression it
// expands into, nil when its template has errors.
func (n *TaggedString) Template() (Node, bool) { return n.expansion, n.template }

// SeqKind is the collection a bracket literal or pattern builds or takes
// apart: a List, a Vector or a Set.
type SeqKind uint8

const (
	SeqList SeqKind = iota
	SeqVector
	SeqSet
)

func (k SeqKind) String() string {
	switch k {
	case SeqVector:
		return "vector"
	case SeqSet:
		return "set"
	}
	return "list"
}

// Visibility is where a declaration may be named from (spec §14
// *Visibility*). The zero value is Internal, the level of a declaration
// written with no modifier.
type Visibility uint8

const (
	// Internal: every file of the declaration's module. No modifier.
	Internal Visibility = iota
	// Public: every file of every module. Written `pub`.
	Public
	// Private: the declaring file alone. Written `private`.
	Private
)

// Visibilities is every Visibility, in declaration order.
var Visibilities = []Visibility{Internal, Public, Private}

// Keyword is the modifier that spells v: "pub", "private", or "" for
// Internal, which has none.
func (v Visibility) Keyword() string {
	switch v {
	case Public:
		return "pub"
	case Private:
		return "private"
	}
	return ""
}

// String names the level: "public", "internal" or "private".
func (v Visibility) String() string {
	switch v {
	case Public:
		return "public"
	case Private:
		return "private"
	}
	return "internal"
}

// ListLit is a bracket literal: `[item, item, ...]`, with spreads anywhere
// among its items (`[x, ..xs]`, `[..a, y, ..b]`), or naming the type it
// builds, `Ids[1, 2]`, `Path[1, 2]`, `.Items[1]`, `Vector[1, 2]`. The
// tokens never say which collection it is: the checker decides Kind from
// the name's declaration, else from the type its position expects (a
// List where nothing fixes it), and records it here, with ShapeHead when
// the literal is the unnamed one where its name's type is expected.
//
// Line and Col are the literal's first token: the `[`, or its name.
type ListLit struct {
	TriviaCarrier
	SpanCarrier
	TypeName TypeExpr // nil for an unnamed literal
	Items    []Node
	// Spreads are the literal's `..` spreads, in the order written.
	Spreads []Spread
	// EndTrivia holds trailing comments / blank lines between the last
	// item and the closing `]`. Mirrors StructLit.EndTrivia — captured
	// so `nomi fmt -w` doesn't silently drop `// comment` tokens sitting
	// before the closing bracket. Distinct from TriviaCarrier.Trailing
	// (reserved for same-line trailing comments on the literal itself).
	EndTrivia []Trivia
	// Kind is analyzer-filled: the collection the literal builds.
	Kind SeqKind
	// ShapeHead is analyzer-filled: the literal is the unnamed one where
	// the name's type is expected. TypeName names the std collection
	// itself (`Vector[1, 2]`), a subtype of a collection (`Short[1, 2]`),
	// whose value is its base's, or, in a literal with spreads, a type over
	// a collection (`Ids[..xs, 3]`), which the unnamed literal builds where
	// it is expected. It is set too for `List`, which the checker reports
	// as no head and then checks as the unnamed literal.
	ShapeHead bool
	// EmbedsEnum is analyzer-filled: the enum the list's elements have when
	// some of them are values of a type that enum `embeds` (`[c, Shape.Dot]`
	// with `c: Circle` is a List<Shape>). Those elements are widened into
	// the enum as the list is built. Empty otherwise.
	EmbedsEnum string
	Line       int
	Col        int
}

func (*ListLit) NodeType() string { return "ListLit" }
func (n *ListLit) LineNum() int   { return n.Line }

// Operands is the literal's elements and its spreads' heads in the order
// written.
func (n *ListLit) Operands() []Node { return Operands(n.Items, n.Spreads) }

// Spread is one `..` of a list, vector, set or map literal: `..xs` in
// `[x, ..xs]`, `..m` in `{"a" => 1, ..m}`. Head is the collection spread
// there, a *CurrentValue for a bare `..` (the value already at the field or
// key of an update the literal is written at). At is the number of the
// literal's elements, or a map's entries, written before it. A literal may
// take any number of spreads, anywhere among its elements.
type Spread struct {
	Head Node
	At   int
	// Line / Col are the position of the `..` token.
	Line int
	Col  int
}

// Operands is items with each spread's head placed where it is written.
func Operands(items []Node, spreads []Spread) []Node {
	if len(spreads) == 0 {
		return items
	}
	out := make([]Node, 0, len(items)+len(spreads))
	next := 0
	for _, s := range spreads {
		out = append(out, items[next:s.At]...)
		out = append(out, s.Head)
		next = s.At
	}
	return append(out, items[next:]...)
}

// IsSpreadHead reports whether n is the head of one of spreads.
func IsSpreadHead(n Node, spreads []Spread) bool {
	for _, s := range spreads {
		if s.Head == n {
			return true
		}
	}
	return false
}

// MapEntry represents a key-value pair in a map literal.
type MapEntry struct {
	Key   Node
	Value Node
}

// MapLit represents a map literal: {key => value, ...}, `{}`, or one with
// spreads, `{..base, key => value, ...}`, `{"a" => 1, ..m, ..n}`. A brace
// literal whose first entry is `key =>` is a map, one whose first is
// `name:` a struct (StructLit), and `{}` the empty map.
//
// TypeName is non-nil for a map literal that names a type built on a map: a
// distinct type over one, `Kvs{"a" => 1}`, or a variant whose payload is
// one, `.Obj{"k" => v}`. nil for `{"a" => 1}`. Line and Col are the
// literal's first token.
type MapLit struct {
	TriviaCarrier
	SpanCarrier
	TypeName TypeExpr // nil for anonymous map literals
	Entries  []MapEntry
	// Spreads are the literal's `..` spreads, in the order written, each
	// with the number of entries before it. The entries and spread maps
	// apply left to right, a later key replacing an earlier one's value, as
	// Map's `+` does.
	Spreads []Spread
	// ShapeHead is analyzer-filled: the literal is the unnamed one where
	// the name's type is expected. TypeName names a subtype of a map
	// (`Scores{"a" => 1}`), whose value is its base's, a type over a map
	// in a literal with spreads (`Kvs{..m, "c" => 3}`), which the unnamed
	// literal builds where it is expected, or std's `Map` itself (`Map{"a"
	// => 1}`), which the checker reports and then checks as the unnamed
	// literal.
	ShapeHead bool
	// EndTrivia holds trailing comments / blank lines between the last
	// entry and the closing `}`. Mirrors StructLit.EndTrivia — captured
	// so `nomi fmt -w` accepts and round-trips trailing in-body comments
	// instead of erroring at the COMMENT token.
	EndTrivia []Trivia
	Line      int
	Col       int
}

func (*MapLit) NodeType() string { return "MapLit" }
func (n *MapLit) LineNum() int   { return n.Line }

// TupleLit is a tuple literal, `(a, b)`. A distinct type over a tuple is
// built by a call, `Pair(1, "x")`. Line and Col are the `(`.
type TupleLit struct {
	TriviaCarrier
	SpanCarrier
	Items []Node
	Line  int
	Col   int
}

func (*TupleLit) NodeType() string { return "TupleLit" }
func (n *TupleLit) LineNum() int   { return n.Line }

type Ident struct {
	TriviaCarrier
	SpanCarrier
	Name string
	Line int
	Col  int
}

func (*Ident) NodeType() string { return "Ident" }
func (n *Ident) LineNum() int   { return n.Line }

// SelfExpr is `self` in expression position. Inside an interface default
// bounded by `where self: Distinct<T>` it is the implementing type's
// constructor: called, `self(x)` builds a `self` from a `T`, and as a value it
// is that constructor function. The checker rejects it anywhere else.
type SelfExpr struct {
	TriviaCarrier
	SpanCarrier
	Line int
	Col  int
}

func (*SelfExpr) NodeType() string { return "SelfExpr" }
func (n *SelfExpr) LineNum() int   { return n.Line }

type TypeIdent struct {
	TriviaCarrier
	SpanCarrier
	Name string
	Line int
	Col  int
}

func (*TypeIdent) NodeType() string { return "TypeIdent" }
func (n *TypeIdent) LineNum() int   { return n.Line }

type Unary struct {
	TriviaCarrier
	SpanCarrier
	Op    string
	Right Node
	Line  int
	Col   int
}

func (*Unary) NodeType() string { return "Unary" }
func (n *Unary) LineNum() int   { return n.Line }

// Is tests whether Value matches Pattern: `block is .Item(_)`. It is a Bool,
// binds nothing, and holds the pattern a `case` arm would. Line and Col are
// the `is` keyword's.
type Is struct {
	TriviaCarrier
	SpanCarrier
	Value   Node
	Pattern Node
	Line    int
	Col     int
}

func (*Is) NodeType() string { return "Is" }
func (n *Is) LineNum() int   { return n.Line }

// Ascription is `value as Type`: Value checked with Type as its expected
// type, as `x: Type = value` checks it. It converts nothing. Line and Col
// are the `as` keyword's.
type Ascription struct {
	TriviaCarrier
	SpanCarrier
	Value Node
	Type  TypeExpr
	Line  int
	Col   int
}

func (*Ascription) NodeType() string { return "Ascription" }
func (n *Ascription) LineNum() int   { return n.Line }

type Binary struct {
	TriviaCarrier
	SpanCarrier
	Left  Node
	Op    string
	Right Node
	// Wrapping marks an arithmetic node whose Int overflow should wrap
	// (two's complement) instead of trapping. Has no surface syntax — it is
	// set only by compiler-synthesized code that needs modular arithmetic,
	// e.g. the `@derive Hashable` hash-mix in analysis/derive_synthesis.go.
	Wrapping bool
	Line     int
	Col      int
}

func (*Binary) NodeType() string { return "Binary" }
func (n *Binary) LineNum() int   { return n.Line }

// GroupedExpr is an explicitly parenthesized expression. It is transparent
// for type checking and evaluation; the formatter keeps it when the grouping
// communicates structure and drops it around obvious atoms.
type GroupedExpr struct {
	TriviaCarrier
	SpanCarrier
	Expr Node
	Line int
	Col  int
}

func (*GroupedExpr) NodeType() string { return "GroupedExpr" }
func (n *GroupedExpr) LineNum() int   { return n.Line }

type If struct {
	TriviaCarrier
	SpanCarrier
	Cond        Node
	CondPattern Node // non-nil for `if Pattern = expr`
	Then        *Block
	Else        Node // *Block, *If, or nil
	// StagePrefix is set on a pipe stage written `|> if f() { ... }`: the
	// parser makes `f()` a stage of its own before this condition-less `if`,
	// and the formatter writes the two back as the one stage they were.
	StagePrefix bool
	// Inline is set on the one-line form, `if c then a else b`: each
	// branch is one expression on the `if`'s line, and no `end` closes it.
	Inline bool
	Line   int
	Col    int
}

func (*If) NodeType() string { return "If" }
func (n *If) LineNum() int   { return n.Line }

// With replaces one application field from this statement to the end of
// the enclosing block, as a `defer` lasts to the end of its block:
//
//	with MyApp.logger = Silent
//	run_import()
//
// The replacement reaches every function called after it in the block, and
// however the block exits the previous value is restored. A `with` is a
// statement and has no value. Target is the application field it replaces,
// spelled as a read is (`MyApp.logger`, `app.MyApp.logger`); an application
// field is read as an ordinary FieldAccess on the application type, and the
// checker identifies those reads.
type With struct {
	TriviaCarrier
	SpanCarrier
	Target *FieldAccess
	Value  Node
	Line   int // the `with` keyword
	Col    int
}

func (*With) NodeType() string { return "With" }
func (n *With) LineNum() int   { return n.Line }

// Defer registers a Unit-returning call to run when the current block exits:
// `defer call(...)`. OnError marks the error-only form, `defer on error
// call(...)`, whose call runs only when the block is left through an error
// exit (spec §9 *`defer`*); OnLine and OnCol are its `on`.
type Defer struct {
	TriviaCarrier
	SpanCarrier
	Call    Node
	OnError bool
	Line    int
	Col     int
	OnLine  int
	OnCol   int
}

func (*Defer) NodeType() string { return "Defer" }
func (n *Defer) LineNum() int   { return n.Line }

// TestDecl is either `test "name" { ... }` or `group "name" { ... }`.
// Test declarations are inert during normal program execution and are run by
// the test runner.
type TestDecl struct {
	TriviaCarrier
	SpanCarrier
	Name  string
	Group bool
	// Subtests is a group's `subtests rows, pattern { ... }` block, which
	// holds the group's clock, boot, setup and tests and repeats them once
	// per row. When it is set, Clock, Boot, Setup and Body are the block's
	// own items, and the block is the group's only item. nil for a group
	// without one, and for a test.
	Subtests *GroupSubtests
	// Clock is the expression in a `clock …` declaration, naming a
	// `testing.Clock` variant: `.Virtual` runs the group's tests in a bubble
	// where time only advances when every task is blocked, `.System` the
	// real clock. nil means the real clock.
	//
	// An expression rather than a keyword so the declaration is the same
	// shape as its neighbors `boot` and `setup` — and so a typo is an
	// ordinary "unknown variant" diagnostic, and editors highlight it
	// like any other enum access.
	//
	// Group declarations only.
	Clock     Node
	ClockLine int
	ClockCol  int
	// ClockLeading / ClockTrailing carry the comments around the `clock`
	// line. It is a bare declaration rather than a node, so it has no
	// TriviaCarrier of its own and the formatter would otherwise drop a
	// comment written above it.
	ClockLeading  []Trivia
	ClockTrailing []Trivia
	// Boot is the call on a group's `boot` line, `boot server.boot(startup)`:
	// a call to an entry file's boot with one Startup argument, which each
	// test in the group runs before its setup and body. nil when the group
	// boots nothing.
	Boot Node
	// Setup is the group's `setup` body, run before each test's body; its
	// value is what a test binds with ContextPattern.
	Setup Node
	// ContextPattern is a test's irrefutable pattern after the name,
	// `test "x", db { ... }`, binding its group's setup value.
	ContextPattern Node
	Body           *Block
	Line           int
	Col            int
	NameLine       int
	NameCol        int
	BootLine       int
	BootCol        int
	SetupLine      int
	SetupCol       int
}

func (*TestDecl) NodeType() string { return "TestDecl" }
func (n *TestDecl) LineNum() int   { return n.Line }

// Assertion is `assert expr` or `refute expr`. Result and Option subjects
// validate their shape and return the original value on success. Custom
// Assertable subjects also return the original value. `assert` and `refute`
// propagate an assertion failure otherwise. The Check flag is used internally
// by testing.check so it can reuse assertion evaluation and rendering.
type Assertion struct {
	TriviaCarrier
	SpanCarrier
	Check  bool
	Refute bool
	Expr   Node
	Line   int
	Col    int
}

func (*Assertion) NodeType() string { return "Assertion" }
func (n *Assertion) LineNum() int   { return n.Line }

// Subtests is `subtests rows, pattern { body }`: the body runs once per
// element of Rows, in order, with Pattern bound to the element. A failed
// assertion in the body ends that row only; once every row has run, the
// statement fails, as one assertion does, when any row failed, and its
// report lists each failing row. Pattern is irrefutable for the element
// type. The statement's value is Unit.
//
// Name is the optional third part, `subtests rows, pattern, name { body }`:
// a String expression evaluated once per row in the scope of Pattern's
// bindings, which a failed row's report shows in place of the rendered row.
// It is nil when the statement has none.
//
// `subtests` is a keyword only where a statement starts with it, an
// expression starts on its line, and a comma follows the expression;
// anywhere else it is an ordinary identifier.
//
// Piped is set on the pipe-stage form, `rows |> subtests pattern { body }`,
// which is the same statement with the pipe's source as Rows: the parser
// builds it only when the pipeline stands as a statement and the stage is
// its last. StageLeading holds the comments on their own lines between the
// rows and the stage's `|>`.
type Subtests struct {
	TriviaCarrier
	SpanCarrier
	Rows         Node
	Pattern      Node
	Name         Node
	Body         *Block
	Piped        bool
	StageLeading []Trivia
	Line         int // the `subtests` keyword
	Col          int
}

func (*Subtests) NodeType() string { return "Subtests" }
func (n *Subtests) LineNum() int   { return n.Line }

// GroupSubtests is the header of `subtests rows, pattern, name { ... }`
// written in a `group`: the group's items inside the block (its TestDecl's
// Clock, Boot, Setup and Body) run once per row, with Pattern bound to the
// row in the boot line, the setup and every test.
//
// Rows is a list literal of literal values, read when the tests are
// collected (GroupRowLabels): each row's tests are cases of their own,
// named with the row. Name is nil or the name of a String column the
// pattern binds, which names each row in place of the rendered row.
//
// EndTrivia holds the comments before the block's closing brace; the
// comments after it, before the group's own brace, are the group body's
// trailing trivia. EndLine and EndCol are the block's closing brace.
type GroupSubtests struct {
	TriviaCarrier
	SpanCarrier
	Rows      Node
	Pattern   Node
	Name      Node
	EndTrivia []Trivia
	Line      int // the `subtests` keyword
	Col       int
	EndLine   int
	EndCol    int
}

func (*GroupSubtests) NodeType() string { return "GroupSubtests" }
func (n *GroupSubtests) LineNum() int   { return n.Line }

// Dbg is `dbg expr`, a debug-print expression that returns the evaluated value.
// Expr is nil only for the pipe-stage form `value |> dbg`, where the piped
// value is supplied by the pipe's checker and IR builder.
type Dbg struct {
	TriviaCarrier
	SpanCarrier
	Expr Node
	Line int
	Col  int
}

func (*Dbg) NodeType() string { return "Dbg" }
func (n *Dbg) LineNum() int   { return n.Line }

// Unwrap is `must expr`, whose expression's type is a Result or an Option:
// `must Map.get(m, k)`. Its value is the payload of Ok or Some; an Err or a
// None traps at the keyword's line. Line and Col are the keyword's
// position.
//
// As a pipe stage, `text |> must String.to_int()` unwraps the stage's
// result: the pipe's Right is the Unwrap, and its Expr the stage.
type Unwrap struct {
	TriviaCarrier
	SpanCarrier
	Expr Node
	Line int
	Col  int
}

func (*Unwrap) NodeType() string { return "Unwrap" }
func (n *Unwrap) LineNum() int   { return n.Line }

// Todo is `todo` or `todo "reason"`, a placeholder for code not yet written.
// It produces no value: reaching it stops the program with
// `todo reached at <file>:<line>` plus `: <reason>` when there is one, so the
// checker gives it whatever type its position expects. Reason is nil for the
// bare form; otherwise it is a string literal with no interpolation (the
// parser rejects any other reason), kept as a node so the formatter can
// reproduce its source form.
type Todo struct {
	TriviaCarrier
	SpanCarrier
	Reason *StringLit
	Line   int
	Col    int
}

func (*Todo) NodeType() string { return "Todo" }
func (n *Todo) LineNum() int   { return n.Line }

// ReasonText is the reason's text, or "" for a bare `todo`.
func (n *Todo) ReasonText() string {
	if n.Reason == nil {
		return ""
	}
	return n.Reason.Value
}

// Unreachable is `unreachable "reason"`, the program's claim that it never
// reaches this point: an invariant it guarantees itself, such as a lookup
// that cannot miss. Like `todo` it produces no value, so the checker gives it
// the type its position expects; unlike `todo` it always leaves its block, it
// is finished code that `nomi build` accepts, and its reason is required.
// Reaching it traps with `line N: unreachable: <reason>`. Reason is a string
// literal with no interpolation (the parser rejects any other reason), kept
// as a node so the formatter can reproduce its source form.
type Unreachable struct {
	TriviaCarrier
	SpanCarrier
	Reason *StringLit
	Line   int
	Col    int
}

func (*Unreachable) NodeType() string { return "Unreachable" }
func (n *Unreachable) LineNum() int   { return n.Line }

// ReasonText is the reason's text.
func (n *Unreachable) ReasonText() string {
	if n.Reason == nil {
		return ""
	}
	return n.Reason.Value
}

// ConcurrentBlock is `concurrent { body }` — the structured-
// concurrency scope from spec §16. The body type-checks
// like a lambda body (last expression is the value; `return` / `try`
// unwind to the block boundary, not the enclosing fn). At runtime
// `Task.spawn(fn -> ...)` calls inside this block spawn goroutines that
// must all be awaited (or explicitly discarded via `_ = Task.await(t)`)
// before the block exits; the runtime cancels any in-flight
// siblings on non-normal exit. Scope is the name written after
// `concurrent` on the opening line (`concurrent scope`), which the body
// reads as the block's std::tasks `Scope`, or nil for a bare `concurrent`.
// It declares that name and reads nothing.
type ConcurrentBlock struct {
	TriviaCarrier
	SpanCarrier
	Scope *Ident
	Body  *Block
	Line  int
	Col   int
}

func (*ConcurrentBlock) NodeType() string { return "ConcurrentBlock" }
func (n *ConcurrentBlock) LineNum() int   { return n.Line }

type Block struct {
	TriviaCarrier
	SpanCarrier
	Stmts   []Node
	Line    int // opening `{`
	Col     int
	EndLine int // closing `}`; zero on synthesized blocks (e.g. lambda bodies)
	EndCol  int
}

func (*Block) NodeType() string { return "Block" }
func (n *Block) LineNum() int   { return n.Line }

// Contains reports whether (line, col) falls strictly between the
// block's opening `{` and closing `}`. False when end positions are
// unset (synthesized blocks).
func (n *Block) Contains(line, col int) bool {
	if n == nil || n.EndLine == 0 {
		return false
	}
	if line < n.Line || line > n.EndLine {
		return false
	}
	if line == n.Line && col <= n.Col {
		return false
	}
	if line == n.EndLine && col >= n.EndCol {
		return false
	}
	return true
}

type Call struct {
	TriviaCarrier
	SpanCarrier
	Func Node
	Args []Node
	// EndTrivia holds the comments in an argument list with no argument,
	// `f( // why` then `)`. An argument's own comments are its
	// ItemComments.
	EndTrivia              []Trivia
	TypeArgs               []TypeExpr // explicit turbofish type args (`f<Int>(x)`); nil when omitted
	InferredDispatchTarget string     // analyzer-filled target for dispatch calls inferred from expected type
	IsTailCall             bool       // set by analysis/tail_position.go
	Line                   int
	Col                    int
}

func (*Call) NodeType() string { return "Call" }
func (n *Call) LineNum() int   { return n.Line }

// DotVariant is the expression-position dot-leading variant shorthand,
// the no-payload (`.Red`) and call-form (`.Circle(1.0)`) cases.
//
// Bare `.X` is a *DotVariant directly; `.X(args)` is a Call whose Func is a
// *DotVariant. The literal-attach forms (`.X{...}`, `.X[...]`, `.X{"k" => v}`)
// produce StructLit / ListLit / MapLit with `TypeName: &DotVariantType{...}`
// rather than wrapping them in a DotVariant — those literal nodes already
// carry the payload directly, and they own their own TypeName slot.
//
// The analyzer resolves the variant against the expected enum type at the
// expression's position, the same as DotVariantType in TypeName slots.
type DotVariant struct {
	TriviaCarrier
	SpanCarrier
	Name string // variant name (e.g. "Red")
	Line int    // position of the leading `.`
	Col  int
	// ResolvedEnum is populated by the analyzer once context determines
	// which enum the leading dot resolves against. See DotVariantType's
	// matching field for the rationale and lifecycle.
	ResolvedEnum string
}

func (*DotVariant) NodeType() string { return "DotVariant" }
func (n *DotVariant) LineNum() int   { return n.Line }

// FieldAccessor is the field accessor shorthand `.name`: a function that
// reads field `name` from its one argument. A chain `.address.city` reads
// each field in turn, and an ordinal reads a tuple item (`.first`). Path holds
// the segments in order, each at its own position.
//
// It stands only where a function is expected. The analyzer types it from
// that expected function type's parameter, as it resolves a `.Variant`
// against the expected enum.
type FieldAccessor struct {
	TriviaCarrier
	SpanCarrier
	Path []*Ident
	Line int // position of the leading `.`
	Col  int
}

func (*FieldAccessor) NodeType() string { return "FieldAccessor" }
func (n *FieldAccessor) LineNum() int   { return n.Line }

// Spelling is the accessor as written: `.address.city`.
func (n *FieldAccessor) Spelling() string {
	var b strings.Builder
	for _, seg := range n.Path {
		b.WriteString(".")
		b.WriteString(seg.Name)
	}
	return b.String()
}

// FilePath is a file named by a path at a use, `db::posts` (spec §14
// *Directory imports*), as the qualifier of a member access:
// `db::posts.post_by_id(1)` is a Call whose Func is a FieldAccess whose
// Object is the FilePath. Segments holds each path segment at its own
// position. A file is not a value, so a FilePath stands only as a
// FieldAccess's Object.
type FilePath struct {
	TriviaCarrier
	SpanCarrier
	Segments []PathSegment
	Line     int
	Col      int
}

// PathSegment is one segment of a path at a use, at its position. It is
// not a node: a segment names a directory or a file, never a binding, so a
// walk over expressions never meets one as a name.
type PathSegment struct {
	Name string
	Line int
	Col  int
}

// PathSpelling joins segments as source writes them: `db::posts`.
func PathSpelling(segs []PathSegment) string {
	parts := make([]string, len(segs))
	for i, seg := range segs {
		parts[i] = seg.Name
	}
	return strings.Join(parts, PathSeparator)
}

func (*FilePath) NodeType() string { return "FilePath" }
func (n *FilePath) LineNum() int   { return n.Line }

// Spelling is the path as written: `db::posts`. It is also the name the
// analyzer binds the file a directory import reaches under.
func (n *FilePath) Spelling() string { return PathSpelling(n.Segments) }

// PathSeparator joins the segments of a file's import path in source.
const PathSeparator = "::"

type FieldAccess struct {
	TriviaCarrier
	SpanCarrier
	Object Node
	Field  *Ident
	Line   int
	Col    int
}

func (*FieldAccess) NodeType() string { return "FieldAccess" }
func (n *FieldAccess) LineNum() int   { return n.Line }

// ---------------------------------------------------------------------------
// Structs
// ---------------------------------------------------------------------------

type StructField struct {
	SpanCarrier
	Name           string
	TypeAnnotation TypeExpr // structured type annotation
	Default        Node     // nil if no default
	// LeadingComments holds COMMENT / BLANK_LINE trivia that sits
	// immediately above this field in the source (between this field
	// and either the opening `{` or the previous field's comma). The
	// formatter renders these lines above the field so inter-field
	// comments round-trip cleanly. Distinct from a TriviaCarrier:
	// StructField is a value type (not a Node); comments on their own
	// lines after the last field belong to the enclosing EndTrivia.
	LeadingComments []Trivia
	// Trailing holds a `// comment` on the line the field ends on
	// (`x: Int // note`, or `x: Int, // note` in a comma-separated list).
	// The formatter keeps it on that line.
	Trailing []Trivia
	// Doc holds `///` doc-comment text attached to the field. The parser
	// (parseStructBody) collects doc comments before every body member,
	// so docs attach to keyword `field` items and old-form bare fields
	// alike. Empty when no doc comment precedes the field.
	Doc  string
	Line int
	Col  int
}

// TypeParam represents a type parameter with position info (e.g., T in Pair<T, U>).
// Bounds carries internal/synthesized interface constraints for this
// parameter. Source-written constraints live in WhereClauses; nil/empty means
// "unbounded."
type TypeParam struct {
	Name   string
	Bounds []TypeExpr
	// Default is the type a use that leaves the argument out takes
	// (`Route<P = Unit>`), or nil. Only a type declaration's parameters
	// may have one (spec §4 *Default type arguments*).
	Default TypeExpr
	// Comments holds the comments around the type parameter in its list.
	Comments ItemComments
	Line     int
	Col      int
}

// StructDef is a nominal record type declared with the `struct` keyword:
//
//	[pub ][opaque ]struct Name[<TypeParams>]{ field1: T, field2: U, ... }
//
// No space between the type name (or type-params) and the opening `{` is a
// formatter convention, not a parser requirement. The optional `opaque`
// modifier publishes the type name while keeping its construction surface
// (constructor, destructuring, field access) module-private — the field
// set IS the representation. See spec §4, *Opaque distinct types*.
type StructDef struct {
	TriviaCarrier
	SpanCarrier
	AttachedTests []AttachedTest // prompt tests attached to this declaration
	Decorators    []Decorator    // `derive` decorators the derive lowering adds; nil when none
	Name          string
	Visibility    Visibility
	// Opaque is set when the parser saw `opaque` before `struct`. It marks
	// the type as opaque per spec §4 *Opaque distinct types*: outside its file the
	// type name is usable (signatures, generic args) but the field set is
	// hidden — no `Name{...}` construction, no destructuring, no field
	// access. The flag flows through to the symbol and StructType during
	// analysis so the opacity boundary is enforced at use sites.
	Opaque     bool
	TypeParams []TypeParam
	// WhereClauses holds declaration-level constraints for type params, e.g.
	// `struct Range<T> where T: Comparable { ... }`.
	WhereClauses []WhereConstraint
	Fields       []StructField
	// EndTrivia holds trailing comments / blank lines that sit between the
	// last field and the closing `}`. The formatter renders these inside
	// the braces so `nomi fmt -w` doesn't drop or refuse them. Kept distinct
	// from TriviaCarrier.Trailing (which is for same-line trailing comments
	// on the StructDef as a whole).
	EndTrivia []Trivia
	// Rule is the subtype rule, the body's last item after every
	// field (`when fn s -> ...`): a function from the struct to Bool that
	// every value of it satisfies (spec §4 *Subtypes*), a lambda
	// or a function's name. Nil for a struct with no rule.
	// RuleLine/RuleCol are the `when` keyword's position. RuleLeading
	// holds the comments and blank lines above the `when` line, and
	// RuleTrailing a comment on the line the rule ends on.
	Rule         Node
	RuleLine     int
	RuleCol      int
	RuleLeading  []Trivia
	RuleTrailing []Trivia
	// Items are the type's own functions and `once`s, written in its body
	// after every field and the rule: each a *FuncDef, *ExternFunc or
	// *OnceBinding, as in an inherent ImplBlock's Items. The front end
	// moves them into the inherent block TypeBodyBlock makes
	// (analysis.LowerDerives), so a checked file's StructDef holds none.
	Items []Node
	Doc   string
	Line  int
	Col   int
}

func (*StructDef) NodeType() string { return "StructDef" }
func (n *StructDef) LineNum() int   { return n.Line }

type StructFieldVal struct {
	Name  string
	Value Node
	// LeadingComments holds COMMENT / BLANK_LINE trivia between this
	// field and either the opening `{` or the previous field's comma.
	// Mirrors StructField.LeadingComments — the enclosing StructLit
	// owns trailing in-body trivia via its EndTrivia slot.
	LeadingComments []Trivia
	// Trailing holds a `// comment` on the line the field or its comma
	// ends on (`a: 1, // note`). The formatter keeps it after the comma.
	Trailing []Trivia
	// Source is a positional element's text as written (StructLit's
	// Positional), for the error that writes it under its field's name;
	// empty when it runs over several lines, and on a named field.
	Source string
	Line   int // position of the field name token, or of a positional element's first token (0 if unknown)
	Col    int
}

type StructLit struct {
	TriviaCarrier
	SpanCarrier
	TypeName TypeExpr
	Fields   []StructFieldVal
	// EmptyMap is analyzer-filled: the literal is `Name{}` and Name is a
	// type over a map or a subtype of one, so it builds that type's empty
	// map.
	EmptyMap bool
	// Positional holds the elements of a named literal written without a
	// field name, `Student{&1.first, &1.second}`, each with an empty Name,
	// its Source and the position of its first token. Nomi does not build a struct by
	// position, so the checker reports any as an error that writes the
	// named form; the parser keeps them so it can.
	Positional []StructFieldVal
	// Spread holds the head expression of a struct-update literal,
	// `{..base, field: value}` — the `base`. Nil for every other struct
	// literal. It is only ever set on the anonymous form (TypeName == nil):
	// the head carries the result type, so `Cfg{..base}` has no meaning and
	// the parser does not produce it. Fields then hold only the overrides,
	// and "missing field" stops being an error because the spread supplies
	// every field (analysis/checker.go's checkStructLitAgainstStruct).
	Spread Node
	// SpreadLine / SpreadCol are the position of the `..` token, used for
	// the position diagnostics and for hover on the spread head.
	SpreadLine int
	SpreadCol  int
	// EndTrivia holds trailing comments / blank lines between the last
	// field and the closing `}`. Covers both nominal struct literals
	// (`Foo{a: 1, // comment\n}`) and the anonymous literal form
	// (`{a: 1, // comment\n}`) since they share this AST node.
	EndTrivia []Trivia
	Line      int
	Col       int
}

func (*StructLit) NodeType() string { return "StructLit" }
func (n *StructLit) LineNum() int   { return n.Line }

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

type EnumVariant struct {
	SpanCarrier
	Name             string
	Kind             string        // "bare", "positional", "struct", or "embedded"
	DataTypeExpr     TypeExpr      // structured type annotation for positional
	Fields           []StructField // fields for struct variants (reuses StructField from struct defs)
	EmbeddedTypeExpr TypeExpr      // type for embedded variants
	// EndTrivia holds trailing comments / blank lines between the last
	// struct-variant field and the closing `}` (struct-shaped variants only).
	// Bare / positional / embedded variants don't have a body to attach
	// trivia to.
	EndTrivia []Trivia
	// LeadingComments holds COMMENT / BLANK_LINE trivia between this
	// variant and the previous variant's `|` separator (or the opening
	// `{` for the first variant). Lets inter-variant comments round-trip
	// cleanly. The enclosing EnumDef.EndTrivia still owns trailing
	// in-body trivia.
	LeadingComments []Trivia
	// Trailing holds a `// comment` on the line the variant ends on
	// (`ToJson // note`). The formatter keeps it on that line.
	Trailing []Trivia
	// Doc holds `///` doc-comment text attached to a keyword `variant`
	// item (`/// docs` lines above `variant Name ...` in a type body).
	// Empty for old-form `|`-separated variants, which never supported
	// doc comments.
	Doc  string
	Line int
	Col  int
}

// EnumDef is a sum type declared with the `enum` keyword:
//
//	[pub ][opaque ]enum Name[<TypeParams>] { Variant1 | Variant2 | ... }
//
// First variant is bare; subsequent variants are pipe-prefixed (`|` is a
// binary separator, not a per-variant prefix). Single-variant enums have
// no `|` at all. The optional `opaque` modifier publishes the type name
// while keeping its variant set module-private — the variant set IS the
// representation. See spec §4, *Opaque distinct types*.
type EnumDef struct {
	TriviaCarrier
	SpanCarrier
	AttachedTests []AttachedTest // prompt tests attached to this declaration
	Decorators    []Decorator    // `derive` decorators the derive lowering adds; nil when none
	Name          string
	Visibility    Visibility
	// Opaque is set when the parser saw `opaque` before `enum`. It marks
	// the type as opaque per spec §4 *Opaque distinct types*: outside its file the
	// type name is usable (signatures, generic args) but the variant set
	// is hidden — no construction of variants, no `case` destructuring,
	// no payload access. The flag flows through to the symbol and EnumType
	// during analysis so the opacity boundary is enforced at use sites.
	Opaque     bool
	TypeParams []TypeParam
	// WhereClauses holds declaration-level constraints for type params, e.g.
	// `enum Box<T> where T: Display { ... }`.
	WhereClauses []WhereConstraint
	Variants     []EnumVariant
	// Items are the type's own functions and `once`s, written in its body
	// after every variant. Mirrors StructDef.Items.
	Items []Node
	// EndTrivia holds trailing comments / blank lines between the last
	// variant and the closing `}`. Mirrors StructDef.EndTrivia.
	EndTrivia []Trivia
	Doc       string
	Line      int
	Col       int
}

func (*EnumDef) NodeType() string { return "EnumDef" }
func (n *EnumDef) LineNum() int   { return n.Line }

// ---------------------------------------------------------------------------
// Distinct types
// ---------------------------------------------------------------------------

// TypeDef defines a distinct-type wrapper, a zero-sized marker or a
// subtype. Each ends with `end`, and its body holds its rule on its first
// line, then its functions (Items):
//
//	type Name InnerType end        → distinct over InnerType (primitive/tuple/generic)
//	type Name end                  → zero-sized marker
//	type Name InnerType            → validated distinct type
//	    when rule
//	end
//	subtype Name Parent            → subtype of Parent, with or without a rule
//	    when rule
//	end
//
// Struct and enum shapes have their own AST nodes (StructDef, EnumDef)
// and are not produced by this declaration. `opaque type Name InnerType`
// makes the inner representation module-private; opaque on a zero-sized
// type is rejected at analysis time.
type TypeDef struct {
	TriviaCarrier
	SpanCarrier
	AttachedTests []AttachedTest // prompt tests attached to this declaration
	Decorators    []Decorator    // `derive` decorators the derive lowering adds; nil when none
	Name          string
	Visibility    Visibility
	Opaque        bool // true for `pub opaque type Name InnerType` — name exported, construction surface module-private. See spec §4, *Opaque distinct types*.
	// TypeParams holds `<T, ...>` after the name (`type Tagged<T> (String, T)`),
	// which the inner type may name; empty for a non-generic distinct.
	TypeParams    []TypeParam
	InnerTypeExpr TypeExpr // structured inner type, nil for zero-sized
	// Subtype is set for a `subtype` declaration: its values are values of
	// its parents, InnerTypeExpr and MoreParents (spec §4 *Subtypes*).
	Subtype bool
	// MoreParents are a subtype's parents after the first, which is
	// InnerTypeExpr: `subtype PositiveInt NonNegativeInt and NonZeroInt`
	// holds NonZeroInt here. Empty for a subtype of one parent
	// and for every `type`, whose `A and B` is its InnerTypeExpr.
	MoreParents []TypeExpr
	// WhereClauses bounds the type parameters, written after the inner
	// type and its parents: `type Sorted<T> List<T> where T: Comparable`.
	// Empty when the declaration writes none.
	WhereClauses []WhereConstraint
	// Rule is the rule after `when`, the first line of the body: a
	// function from the inner type to Bool that every value of the type
	// satisfies, a lambda or a function's name (spec §4 *Subtypes*,
	// *Validated types*). Optional on both keywords. Nil when the
	// declaration writes none. RuleLine/RuleCol are the `when` keyword's
	// position. RuleLeading holds the comments above the `when` line, and
	// RuleTrailing a comment on the line the rule ends on.
	Rule         Node
	RuleLine     int
	RuleCol      int
	RuleLeading  []Trivia
	RuleTrailing []Trivia
	// Items are the type's own functions and `once`s, written in its body
	// after the rule. Mirrors StructDef.Items.
	Items []Node
	// EndTrivia holds the comments and blank lines between the body's last
	// line and its `end`. Mirrors StructDef.EndTrivia.
	EndTrivia []Trivia
	Doc       string
	Line      int
	Col       int
}

func (*TypeDef) NodeType() string { return "TypeDef" }
func (n *TypeDef) LineNum() int   { return n.Line }

// ---------------------------------------------------------------------------
// Type aliases
// ---------------------------------------------------------------------------

// RangeLit is a range literal in expression position. The six syntactic
// forms (`1..5`, `1..=5`, `..5`, `..=5`, `1..`, `..`) all map to one
// node — Start nil means "implicit 0" and End nil means "unbounded."
// Inclusive distinguishes `..` (false) from `..=` (true). When End is
// nil, Inclusive is canonically false (no upper bound to be inclusive
// of).
type RangeLit struct {
	TriviaCarrier
	SpanCarrier
	Start     Node
	End       Node
	Inclusive bool
	Line      int
	Col       int
}

func (*RangeLit) NodeType() string { return "RangeLit" }
func (n *RangeLit) LineNum() int   { return n.Line }

// TypeAlias defines a transparent type synonym (`typealias Name Target`)
// or a bound alias (`typealias Name A and B`). Exactly one of
// TargetTypeExpr or Bounds is populated:
//
//   - TargetTypeExpr non-nil, Bounds empty   → regular type alias
//   - TargetTypeExpr nil, Bounds non-empty   → bound alias
//
// A bound alias is usable only in `where` bounds (`where T: Name`) and in
// other bound-alias definitions; using it as a value type is rejected by the
// checker.
type TypeAlias struct {
	TriviaCarrier
	SpanCarrier
	AttachedTests  []AttachedTest // prompt tests attached to this declaration
	Name           string
	Visibility     Visibility
	TargetTypeExpr TypeExpr   // structured target type (single-type alias)
	Bounds         []TypeExpr // bound list when RHS is `A and B` (bound alias)
	// TypeParams holds `<T, ...>` after the name (`typealias Pair<T> (T,
	// T)`), which the target names; WhereClauses bounds them, after the
	// target (`typealias Sortable<T> List<T> where T: Comparable`). A use
	// of the alias is its target at the use's type arguments.
	TypeParams   []TypeParam
	WhereClauses []WhereConstraint
	Doc          string
	Line         int
	Col          int
}

func (*TypeAlias) NodeType() string { return "TypeAlias" }
func (n *TypeAlias) LineNum() int   { return n.Line }

// ---------------------------------------------------------------------------
// Statements
// ---------------------------------------------------------------------------

type Binding struct {
	TriviaCarrier
	SpanCarrier
	Name           string
	TypeAnnotation TypeExpr // structured type annotation, nil if absent
	Value          Node
	Line           int
	Col            int
}

func (*Binding) NodeType() string { return "Binding" }
func (n *Binding) LineNum() int   { return n.Line }

// PatternDestructure binds a general pattern using assertion semantics:
//
//	assert pattern = expr
//
// The RHS is evaluated as an ordinary expression; `assert` marks the pattern
// match itself as the assertion. On mismatch, evaluation produces an
// AssertionFailure instead of an ordinary destructuring error.
type PatternDestructure struct {
	TriviaCarrier
	SpanCarrier
	Pattern    Node
	Value      Node
	AssertLine int
	AssertCol  int
	Line       int
	Col        int
}

func (*PatternDestructure) NodeType() string { return "PatternDestructure" }
func (n *PatternDestructure) LineNum() int   { return n.Line }

// PatternBinding binds a pattern, optionally followed by an `else` branch
// that runs when the value does not match:
//
//	(a, _) = pair
//	{x:, y: b} = point
//	Meters(n) = distance
//	Some(email) = user.email else { return Err("no email") }
//	Ok(user) = load(id) else {
//	    Err(e) -> return Err("loading: ${e}")
//	}
//
// The names the pattern binds are in scope for the rest of the enclosing
// block.
type PatternBinding struct {
	TriviaCarrier
	SpanCarrier
	Pattern Node
	Value   Node
	Else    *BindingElse // nil when the binding has no `else`
	Line    int
	Col     int
}

func (*PatternBinding) NodeType() string { return "PatternBinding" }
func (n *PatternBinding) LineNum() int   { return n.Line }

// ElseNodes returns what the binding's else runs, in source order: its block,
// or each arm's guard (when present) and body. Arm patterns are not included.
// It is empty when the binding has no else.
func (n *PatternBinding) ElseNodes() []Node {
	if n.Else == nil {
		return nil
	}
	if n.Else.Block != nil {
		return []Node{n.Else.Block}
	}
	var out []Node
	for _, arm := range n.Else.Arms {
		if arm.Guard != nil {
			out = append(out, arm.Guard)
		}
		if arm.Body != nil {
			out = append(out, arm.Body)
		}
	}
	return out
}

// BindingElse is the `else` of a PatternBinding. Exactly one of Block and
// Arms is set: Block for a value on the `else`'s line or a body below it,
// Arms when the lines below hold case arms matched against the value the
// pattern did not match.
//
// Line/Col locate the `else` keyword and EndLine/EndCol the arms form's
// `end`; trivia after the last arm is the BindingElse's own trailing
// trivia, as it is a Case's.
type BindingElse struct {
	TriviaCarrier
	SpanCarrier
	Block   *Block
	Arms    []CaseBranch
	Line    int
	Col     int
	EndLine int
	EndCol  int
}

func (*BindingElse) NodeType() string { return "BindingElse" }
func (n *BindingElse) LineNum() int   { return n.Line }

// UncheckedSubtype builds a value of a subtype from Value, a value of
// its base, without evaluating its rule: the last step of the `option_from`
// the front end generates for a subtype, once the rules hold (spec §4
// *Subtypes*). No source writes one.
type UncheckedSubtype struct {
	TriviaCarrier
	SpanCarrier
	// Subtype is the subtype's name in its declaring file.
	Subtype string
	Value   Node
	Line    int
	Col     int
}

func (*UncheckedSubtype) NodeType() string { return "UncheckedSubtype" }
func (n *UncheckedSubtype) LineNum() int   { return n.Line }

// SubtypeRule is the call of a subtype's rule, Rule, on Value that a
// generated `option_from` makes (spec §4 *Subtypes*): a Bool, and
// False when the rule traps, so `option_from` answers None for a value whose
// rule traps. No source writes one.
type SubtypeRule struct {
	TriviaCarrier
	SpanCarrier
	Rule  Node
	Value Node
	Line  int
	Col   int
}

func (*SubtypeRule) NodeType() string { return "SubtypeRule" }
func (n *SubtypeRule) LineNum() int   { return n.Line }

// SubtypeParentCheck is the test a generated `option_from` makes of its
// argument against the subtype's parent, the type it narrows. The front
// end writes both forms, since a parent declared in another file may or may
// not be a subtype itself; the checker checks the one that applies and
// records which (analysis.FileAnalysis.SubtypeParents). Subtype is
// `Parent.option_from(value)`, for a parent that is a subtype; Plain is
// `Some(value)`, for a parent that is the base. Both are Option<Parent>.
type SubtypeParentCheck struct {
	TriviaCarrier
	SpanCarrier
	// Parent is the type the subtype narrows, as its declaration
	// writes it.
	Parent  TypeExpr
	Subtype Node
	Plain   Node
	Line    int
	Col     int
}

func (*SubtypeParentCheck) NodeType() string { return "SubtypeParentCheck" }
func (n *SubtypeParentCheck) LineNum() int   { return n.Line }

type ExprStmt struct {
	TriviaCarrier
	SpanCarrier
	Expr Node
	Line int
	Col  int
}

func (*ExprStmt) NodeType() string { return "ExprStmt" }
func (n *ExprStmt) LineNum() int   { return n.Line }

// ErrorNode stands in for a run of source the parser could not read. It
// holds the span of the tokens that were skipped and the message the
// failing production produced.
//
// Only parser.ParseResilient creates one. parser.Parse and
// parser.ParseWithRecovery never do, so an ErrorNode cannot reach the IR
// builder: `nomi run` and `nomi test` parse strictly and refuse a file with
// a syntax error before any AST exists.
//
// The purpose is the LSP. An ErrorNode inside a function body lets the
// enclosing declaration survive the parse, so the builder still records
// the function's parameters and locals and completion has scopes to
// offer at the cursor. See parser.ParseResilient.
type ErrorNode struct {
	TriviaCarrier
	SpanCarrier
	Message string
	Line    int
	Col     int
	EndLine int
	EndCol  int
}

func (*ErrorNode) NodeType() string { return "ErrorNode" }
func (n *ErrorNode) LineNum() int   { return n.Line }

// ---------------------------------------------------------------------------
// Interfaces
// ---------------------------------------------------------------------------

// InterfaceMethod represents a method signature in an interface definition.
//
// Open is set when the parser saw the `open` modifier before `fn` on a
// default method (a method with a non-nil Body). It marks the default as
// an extension point — `impl Iface for T { fn name(...) }` or a type-body
// method satisfying `Iface` is allowed to override it. Default methods are
// final by default; the analyzer rejects
// overrides of a non-Open default. Required methods (Body == nil) ignore
// this flag — they always need an implementation and `open` is meaningless on
// them (the parser rejects `open fn name(...) -> T` without a body).
type InterfaceMethod struct {
	TriviaCarrier
	SpanCarrier
	Name string
	// TypeParams holds the explicit method-local generic header:
	// `fn prefer<K>(...)`. Interface method-local type variables must be
	// declared here; unlike free functions, interface methods do not invent
	// implicit method-local generics from bare PascalCase names in the
	// signature.
	TypeParams []TypeParam
	// Params reuses the regular function-parameter node, so interface methods
	// support the same param surface as a free `fn` (type annotations, trailing
	// default values, destructuring) through the one shared param parser —
	// rather than a bespoke, perpetually-lagging copy.
	Params          []Param
	ParamsEndTrivia []Trivia // the comments in a parameter list with no parameter, `f( // why` then `)`
	ReturnTypeExpr  TypeExpr // structured return type annotation, nil if absent
	Body            Node     // nil for abstract methods, *Block for default implementations
	Open            bool     // `open fn name(...)` with a body / `open host fn ...` — default may be overridden
	// Extern marks a host-backed default: `host fn name(...) -> T` (no Nomi
	// body — the host provides the implementation, shared by every
	// implementor). A contract method like a Nomi default, but supplied by
	// the runtime rather than an interface body block. Combines with Open
	// (`open host fn` — an overridable host-backed default).
	Extern bool
	// Doc holds `///` doc-comment text attached to the method (the lines
	// immediately above `fn` / `open fn` in the interface body). The
	// formatter re-emits it above the signature so `nomi fmt -w` doesn't
	// delete user docs.
	Doc string
	// WhereClauses carries a method-level `where T: Comparable, K: Hashable`
	// clause, parsed after the return type. It constrains a type variable
	// already in scope — the interface's own type param (`T`) or an explicit
	// method-local (`K`) — for this one method, without re-declaring it.
	// This is the mechanism behind constrained interface defaults and
	// constrained required signatures.
	WhereClauses []WhereConstraint
	Line         int
	Col          int
}

// WhereConstraint is one `Name: Bound [and Bound]*` entry in a `where` clause.
// Name refers to a type variable in scope, and Bounds are the interfaces it
// must implement.
type WhereConstraint struct {
	Name   string
	Bounds []TypeExpr
	Line   int
	Col    int
}

func (*InterfaceMethod) NodeType() string { return "InterfaceMethod" }
func (n *InterfaceMethod) LineNum() int   { return n.Line }

// InterfaceDef represents an interface definition: Interface Name { methods... }
type InterfaceDef struct {
	TriviaCarrier
	SpanCarrier
	AttachedTests []AttachedTest // prompt tests attached to this declaration
	Name          string
	Visibility    Visibility
	TypeParams    []TypeParam
	WhereClauses  []WhereConstraint
	Methods       []InterfaceMethod
	// EndTrivia holds trailing comments / blank lines between the last
	// member and the closing `}`. Mirrors StructDef.EndTrivia.
	EndTrivia []Trivia
	Doc       string
	Line      int
	Col       int
	EndLine   int // closing `}`; for ScopeAt span of the type-param scope
	EndCol    int
}

func (*InterfaceDef) NodeType() string { return "InterfaceDef" }
func (n *InterfaceDef) LineNum() int   { return n.Line }

// ImplBlock is the core impl IR node. It is produced two ways:
//
//   - Directly by the parser for the `impl Iface for Type { ... }` surface
//     form:
//
//     impl Display for Money { fn to_string(m: Money) -> String { ... } }
//     impl<T> Iter for Box<T> { fn next(b: Box<T>) -> Option<(T, Box<T>)> { ... } }
//
//     The interface is named once before `for`; methods inside are plain
//     `fn` / `host fn` because the header names the single interface.
//     Two interfaces on one type = two separate blocks.
//
//   - By LowerDerives, which synthesizes receiver/interface blocks for
//     structural derives, and makes the inherent block of the functions a
//     type's body holds (LowerTypeBodies, TypeBody).
//
// Items inside the block define functions on the receiver type (and, for
// interface impls, satisfy the named interface). Concrete impl blocks spell
// the receiver type explicitly in signatures; `self` is only a placeholder in
// interface declarations.
//
// Interface is nil for inherent blocks; non-nil (the type-expr written before
// `for`) for interface impls. Receiver is the type-expr after `for` (or the
// lone type-expr for an inherent block) — non-nil for every top-level block.
// Generics holds the optional `<T, U>` header clause. WhereClauses holds the
// optional block-level constraints for those params. Items are the body
// declarations — each is a *FuncDef or *ExternFunc (the only two forms the body
// admits), carrying its own leading doc comments and decorators via the
// embedded node.
type ImplBlock struct {
	TriviaCarrier
	SpanCarrier
	AttachedTests []AttachedTest // prompt tests attached to this declaration
	Interface     TypeExpr       // nil for inherent blocks; the interface type-expr before `for` otherwise
	Receiver      TypeExpr       // the receiver type-expr (after `for`, or the lone type-expr for inherent)
	Generics      []TypeParam
	WhereClauses  []WhereConstraint
	Items         []Node // each is a *FuncDef or *ExternFunc
	// EndTrivia holds trailing comments / blank lines between the last
	// item and the closing `}`. Mirrors StructDef.EndTrivia / InterfaceDef.EndTrivia.
	EndTrivia []Trivia
	Doc       string
	Line      int
	Col       int
	EndLine   int // closing `}`; for ScopeAt span of the self/generics scope
	EndCol    int
	// SynthOriginLine / SynthOriginCol are the source position of the
	// declaration this block was SYNTHESIZED for (`@derive`, or the
	// universal-default Debug). Zero on every hand-written block.
	//
	// A synthesized block's own Line/Col live in the analyzer's synth-band
	// (analysis.IsSynthesizedLine) and name a position no programmer can
	// navigate to and no editor can resolve, so a diagnostic about one must
	// report HERE instead. Recorded on the node rather than recovered from
	// the position, because the position is deliberately not invertible.
	SynthOriginLine int
	SynthOriginCol  int
	// TypeBody is set on the inherent block that holds the functions
	// written in a type's body (TypeBodyBlock), which every pass after
	// the front end reads as the type's inherent block.
	TypeBody bool
	// pending is what a front-end pass wrote for the block when whether
	// the block exists waits on names resolving (Withhold). Unexported,
	// so no walk or copy sees it: until Release keeps it, the block is an
	// empty inherent block. internal/ast/astcodec writes it by hand
	// (WithheldParts, SetWithheldParts), since the stdlib's state holds
	// analyzed trees.
	pending implPending
}

// implPending is a withheld block's header interface and items.
type implPending struct {
	withheld bool
	iface    TypeExpr
	items    []Node
}

func (*ImplBlock) NodeType() string { return "ImplBlock" }
func (n *ImplBlock) LineNum() int   { return n.Line }

// Withhold sets the block's interface and items aside, leaving it an
// empty inherent block, until Release decides whether it exists. A pass
// that writes a block for a declaration before the names the
// declaration's meaning depends on resolve withholds it, and the
// analyzer releases it once they have.
func (n *ImplBlock) Withhold() {
	n.pending = implPending{withheld: true, iface: n.Interface, items: n.Items}
	n.Interface, n.Items = nil, nil
}

// Withheld reports whether the block was withheld, whatever Release
// decided since.
func (n *ImplBlock) Withheld() bool { return n.pending.withheld }

// WithheldParts answers the interface and items a withheld block set
// aside, whatever Release decided since; ok is false for a block never
// withheld.
func (n *ImplBlock) WithheldParts() (iface TypeExpr, items []Node, ok bool) {
	if !n.pending.withheld {
		return nil, nil, false
	}
	return n.pending.iface, n.pending.items, true
}

// SetWithheldParts makes the block one withheld with iface and items set
// aside, leaving what it holds now as it is: a codec reads back with it a
// block it wrote through WithheldParts.
func (n *ImplBlock) SetWithheldParts(iface TypeExpr, items []Node) {
	n.pending = implPending{withheld: true, iface: iface, items: items}
}

// Released reports whether a withheld block holds what was set aside.
func (n *ImplBlock) Released() bool { return n.pending.withheld && n.Items != nil }

// Release gives a withheld block what was set aside when keep is true and
// empties it when keep is false. Each build decides again, so a block a
// later build reads is as that build's names say. It writes only when the
// answer changes.
func (n *ImplBlock) Release(keep bool) {
	if !n.pending.withheld || n.Released() == keep {
		return
	}
	if keep {
		n.Interface, n.Items = n.pending.iface, n.pending.items
		return
	}
	n.Interface, n.Items = nil, nil
}

// ImplConformance is one derive declaration:
//
//	derive Equatable for Point
//
// Manual implementations are written as `impl Iface for Type { ... }` blocks.
// Interface is the base-name interface type-expr (`Iter`, never `Iter<T>` —
// type args are rejected at parse). Interfaces is retained for internal callers
// that construct legacy multi-interface nodes; source derive declarations carry
// exactly one interface. Receiver is the type being derived for. Derive
// requests the structurally-synthesized impl and has no method body. Options is
// the optional compile-time codegen configuration expression in
// `derive Iface for Type with Options{...}`.
type ImplConformance struct {
	TriviaCarrier
	SpanCarrier
	AttachedTests []AttachedTest // prompt tests attached to this declaration
	Interface     TypeExpr       // base-name interface type-expr
	Interfaces    []TypeExpr     // optional internal list; source uses one interface
	Receiver      TypeExpr       // receiver type in `derive ... for Receiver`
	Options       Node           // optional expression after `with`
	Generics      []TypeParam    // optional derive header generics
	WhereClauses  []WhereConstraint
	Derive        bool // true for `derive Iface`
	Doc           string
	Line          int
	Col           int
}

func (*ImplConformance) NodeType() string { return "ImplConformance" }
func (n *ImplConformance) LineNum() int   { return n.Line }

// Decorator is a compiler-internal directive on a type declaration. Source
// has no decorators (the parser rejects `@name`); the derive lowering
// (analysis.LowerDerives) turns each `derive Iface for Type` declaration into
// a `derive` Decorator on its type, whose Args are the interface TypeExprs.
type Decorator struct {
	TriviaCarrier
	SpanCarrier
	Name    string // The decorator name without the leading `@` ("derive")
	Args    []Node // Each arg is a TypeExpr or *Ident depending on the decorator
	Options Node   // internal derive options carried from `derive ... with ...`
	Line    int
	Col     int
}

func (*Decorator) NodeType() string { return "Decorator" }
func (n *Decorator) LineNum() int   { return n.Line }

// AttachedTest is a prompt test associated with the declaration that follows
// it. It is a real runnable test body, not a doc-comment convention.
type AttachedTest struct {
	TriviaCarrier
	SpanCarrier
	Body                 *Block
	Kind                 string // "test", "assert", or "refute"
	Inline               bool
	DocAfter             string // doc comments written after this attached test and before the declaration
	After                []AttachedTestAfter
	TrailingPromptBlanks int
	Line                 int
	Col                  int
	EndLine              int
	EndCol               int
}

func (*AttachedTest) NodeType() string { return "AttachedTest" }
func (n *AttachedTest) LineNum() int   { return n.Line }

type AttachedTestAfter struct {
	IsDoc  bool
	Doc    string
	Trivia Trivia
}

// TestClockVariant reads the variant out of a `clock …` declaration on a
// `group`, accepting every spelling that names one: the `.Virtual`
// shorthand and the qualified `Clock.Virtual` / `testing.Clock.Virtual`.
//
// Reading it syntactically is safe because the analyzer has already
// type-checked the expression against `testing.Clock` (checker.checkTestClock)
// — so a qualified spelling needs std/testing imported, a misspelled variant
// is an unknown-variant error, and a non-clock expression is a type mismatch,
// all before this runs. What is left here is extracting a name the checker has
// already validated.
//
// It is READ rather than EVALUATED because the clock has to be known before a
// case runs, while `boot` and `setup` run inside it. Nothing evaluates the
// clause expression, so a builder that does not lower it is complete rather
// than partial.
//
// It lives here, and not beside either caller, because there are two callers
// and this rule decides observable behavior: `internal/frontend` and
// `internal/irbuild` both read a group's clock from it. Two copies could
// disagree about which clock a group runs under, which is a wrong ANSWER and
// not a refusal. rt links no front end, so the rule cannot live there.
func TestClockVariant(n Node) (string, bool) {
	var name string
	switch v := n.(type) {
	case *DotVariant:
		name = v.Name
	case *FieldAccess:
		if v.Field == nil {
			return "", false
		}
		name = v.Field.Name
	default:
		return "", false
	}
	if name != "Virtual" && name != "System" {
		return "", false
	}
	return name, true
}

// AttachedTestsOf returns the attached tests a declaration carries, or nil for
// a node that cannot carry any.
//
// The field is repeated across every declaration kind rather than living on a
// shared embedded type, so reading it is a type switch. This is that switch,
// once: the analyzer, the doc generator, and the IR builder all need the same
// answer, and separate copies would drift the moment a declaration kind gained
// attached-test support.
func AttachedTestsOf(n Node) []AttachedTest {
	switch v := n.(type) {
	case *FuncDef:
		return v.AttachedTests
	case *ExternFunc:
		return v.AttachedTests
	case *StructDef:
		return v.AttachedTests
	case *EnumDef:
		return v.AttachedTests
	case *TypeDef:
		return v.AttachedTests
	case *ExternType:
		return v.AttachedTests
	case *TypeAlias:
		return v.AttachedTests
	case *InterfaceDef:
		return v.AttachedTests
	case *ImplBlock:
		return v.AttachedTests
	case *ImplConformance:
		return v.AttachedTests
	case *OnceBinding:
		return v.AttachedTests
	default:
		return nil
	}
}

// ---------------------------------------------------------------------------
// Imports
// ---------------------------------------------------------------------------

// ImportStmt represents an import statement.
// ModulePath contains positioned nodes for each slash-separated path segment.
// Names contains positioned nodes for explicitly imported items. An empty Names
// slice is a file import: `import std::io` binds an imported file API object
// under the last path segment (`io`) unless ModuleAlias supplies a local alias.
// Import aliasing:
//   - ModuleAlias is set by file aliases: `import std::io as console`.
//   - Aliases is a parallel slice to Names (same length) used for selective
//     aliases: `import mod.{Name as Alias}`. Aliases[i] is nil when the i-th
//     selected name has no alias.
//
// Re-export:
//   - Pub is set by `pub import`: the statement re-exports every item it
//     selects, under its local name (the `as` alias when there is one). In
//     a block, `pub import { ... }`, every entry carries it. It never marks
//     an import that binds a file (`pub import leaf`, or `self` naming the
//     file): a file cannot be re-exported, and the parser rejects both.
type ImportStmt struct {
	TriviaCarrier
	SpanCarrier
	ModulePath []Node // *Ident or *TypeIdent for each path segment
	// FileSegments is how many leading ModulePath segments are the file
	// path; the segments after it are owners written after a `.` (`Shape`
	// in `shape.Shape.{Circle}`). The file path is the `/`-joined part and
	// any lowercase segment written after a `.` (`io` in `std.io.print`):
	// an owner is a type, and only a trailing run of PascalCase segments
	// is owners. Zero when the import was not parsed from source.
	FileSegments int
	Names        []Node // *Ident or *TypeIdent for each imported name
	Aliases      []Node // parallel to Names; nil entry = no alias for that name
	ModuleAlias  Node   // alias for empty-name file imports
	Pub          bool   // `pub import`: re-export every selected item
	// Braced is set for the selective-list forms — `mod.{A, B}` and the
	// drill-through `mod.Owner.{A, B}`. It distinguishes them from the
	// plain `mod: Owner.Name`, which names one thing rather than
	// navigating to it: with braces the owner segment is a path step the
	// reader can hover on its own, without them the whole dotted string
	// is a single name.
	Braced bool
	// IncludeParent is set when the selective brace list carries the
	// `self` marker — `std/foo.{self, X, Y}` lifts X and Y AND binds
	// the LHS (`foo` as module owner, or `Option` as enum for the drill-through
	// form `std/option.Option.{self, Some, None}`). `{self}` alone is allowed
	// and imports only that parent binding.
	IncludeParent bool
	// SelfLine / SelfCol record the source position of the `self` token
	// when IncludeParent is true. The analyzer registers a definition
	// entry at this position so LSP hover and go-to-definition on `self`
	// route to the LHS module/enum, mirroring the trailing path segment.
	// Both are zero when IncludeParent is false.
	SelfLine int
	SelfCol  int
	// PathUses are the paths the import's scope writes below the name a
	// path-only import binds, each without that name and with `::` between
	// its segments, sorted and once each: `users` and `reports::daily` for
	// `import views::admin` in a file that writes `admin::users.index(rows)`
	// and `admin::reports::daily.show()`. The parser sets it from the file's
	// text (NotePathUses); it does not know whether the import names a file
	// or a directory. When it names a directory, these are the files the
	// import reaches, and the only ones a build loads through it (spec §14
	// *Directory imports*). Nil for a selective import.
	PathUses []string
	Line     int
	Col      int
}

func (*ImportStmt) NodeType() string { return "ImportStmt" }
func (n *ImportStmt) LineNum() int   { return n.Line }

// ImportBlock represents `import { entry1, entry2, ... }` — a block-form
// import that bundles multiple import entries into one statement. Each
// entry is an *ImportStmt with the same shape it would have if written
// standalone (module path plus explicit item selectors). The
// analyzer and runtime iterate Entries and process each like a regular
// import; the formatter preserves the block shape on output.
type ImportBlock struct {
	TriviaCarrier
	SpanCarrier
	Entries []*ImportStmt
	// Pub is set by `pub import { ... }`; every entry carries it too.
	Pub bool
	// EndTrivia holds comments / blank-line trivia between the last entry and
	// the closing `}` (the analog of AnonStructType.EndTrivia). Without it a
	// trailing in-block comment has nowhere to live and would be dropped.
	EndTrivia []Trivia
	Line      int
	Col       int
}

func (*ImportBlock) NodeType() string { return "ImportBlock" }
func (n *ImportBlock) LineNum() int   { return n.Line }

// ImportNodeName extracts the string name from an import node (*Ident or *TypeIdent).
func ImportNodeName(n Node) string {
	switch v := n.(type) {
	case *Ident:
		return v.Name
	case *TypeIdent:
		return v.Name
	default:
		return ""
	}
}

// ---------------------------------------------------------------------------
// Once bindings
// ---------------------------------------------------------------------------

// OnceBinding represents a module- or container-level `once name: T = expression`.
// The RHS is evaluated lazily on first access and cached forever.
type OnceBinding struct {
	TriviaCarrier
	SpanCarrier
	AttachedTests  []AttachedTest // prompt tests attached to this declaration
	Name           string
	Visibility     Visibility
	TypeAnnotation TypeExpr
	Value          Node
	Doc            string
	Line           int
	Col            int
	// Expansion is set on the value a `noun` declaration expanded into: it
	// keeps the declaration and the catalogs it read. Nil for a `once` as
	// the parser reads it.
	Expansion *Expansion
}

func (*OnceBinding) NodeType() string { return "OnceBinding" }
func (n *OnceBinding) LineNum() int   { return n.Line }

// ---------------------------------------------------------------------------
// Keyword declarations
// ---------------------------------------------------------------------------

// KeywordDecl is a top-level declaration written by the general rule
//
//	[pub] keyword name [(params)] [-> type] [[Tag]raw body]
//
// whose keyword the grammar does not know: `phrase cart_items(count: Int)
// `{$count :integer} items“. Two names in a row start nothing else at the
// top of a file, so the rule takes nothing from other declarations. What a
// declaration means is its keyword's: internal/analysis expands each
// keyword it builds in (`phrase`, `noun`) into declarations the checker
// checks (analysis.ExpandDeclarations), and rejects any other.
//
// Line and Col are the keyword's position; NameLine and NameCol the
// name's. HasParams records a written parameter list, `()` included. Body
// is the raw (backtick) string, nil when none is written, positioned at
// its opening backtick; BodyTag is the typed-literal tag written right
// before it, empty for none. BodyCol is the column a multi-line body's
// lines start at once the indentation rule has stripped them (Token.Indent
// plus one), so that a byte of Body.Value can be placed back in the
// source, and zero for a one-line body, which starts one past Body.Col.
type KeywordDecl struct {
	TriviaCarrier
	SpanCarrier
	Keyword         string
	Name            string
	Visibility      Visibility
	HasParams       bool
	Params          []Param
	ParamsEndTrivia []Trivia // the comments in a parameter list with no parameter
	ReturnTypeExpr  TypeExpr
	Body            *StringLit
	BodyTag         string
	BodyCol         int
	Doc             string
	Line            int
	Col             int
	NameLine        int
	NameCol         int
}

func (*KeywordDecl) NodeType() string { return "KeywordDecl" }
func (n *KeywordDecl) LineNum() int   { return n.Line }

// KeywordEndCol is the column after the keyword.
func (n *KeywordDecl) KeywordEndCol() int {
	return n.Col + len(n.Keyword)
}

// TagCol is the column of the body's tag, which ends at the opening
// backtick; zero when the body has none.
func (n *KeywordDecl) TagCol() int {
	if n.Body == nil || n.BodyTag == "" {
		return 0
	}
	return n.Body.Col - len(n.BodyTag)
}

// BodyPosition is the source line and byte column of byte offset of
// n.Body.Value. It assumes the source has no carriage returns, as the
// lexer's columns do.
func (n *KeywordDecl) BodyPosition(offset int) (line, col int) {
	if n.Body == nil {
		return n.Line, n.Col
	}
	text := n.Body.Value
	if offset > len(text) {
		offset = len(text)
	}
	if !n.Body.Triple {
		return n.Body.Line, n.Body.Col + 1 + offset
	}
	before := text[:offset]
	nl := 0
	last := -1
	for i := 0; i < len(before); i++ {
		if before[i] == '\n' {
			nl++
			last = i
		}
	}
	return n.Body.Line + 1 + nl, n.BodyCol + (offset - last - 1)
}

// ---------------------------------------------------------------------------
// Embedded files
// ---------------------------------------------------------------------------

// EmbedDecl is `[pub] embed name `patterns“: a value holding the files
// its patterns name, read when the program is compiled (spec §18
// *Embedded files*). It is written by the keyword-declaration rule, and
// the parser reads it into this node: Patterns are the body's patterns,
// split at white space, each with its position. The front end resolves
// them from the package root and expands the declaration
// into the `once` it names, whose value is an EmbeddedFiles
// (analysis.ExpandDeclarations).
//
// Line and Col are the keyword's position, NameLine and NameCol the
// name's. Body is the backtick string as written, positioned at its
// opening backtick; BodyCol is as KeywordDecl's.
type EmbedDecl struct {
	TriviaCarrier
	SpanCarrier
	Name       string
	Visibility Visibility
	Body       *StringLit
	BodyCol    int
	Patterns   []EmbedPattern
	Doc        string
	Line       int
	Col        int
	NameLine   int
	NameCol    int
}

func (*EmbedDecl) NodeType() string { return "EmbedDecl" }
func (n *EmbedDecl) LineNum() int   { return n.Line }

// KeywordEndCol is the column after `embed`.
func (n *EmbedDecl) KeywordEndCol() int { return n.Col + len("embed") }

// EmbedPattern is one pattern of an `embed` body: its text, unquoted, and
// where it is written. Line and Col are its first character's (the
// opening quote of a quoted pattern), and Width is how many bytes of the
// source line it takes, quotes included.
type EmbedPattern struct {
	Text  string
	Line  int
	Col   int
	Width int
}

// EmbeddedFiles is the value of the `once` an `embed` declaration expands
// into: every file its patterns matched, by its path from the module
// root, in path order, with where its contents are. Its type is
// `List<(String, Int, Int)>`, each file's path, handle and size, which
// std::embed's private constructor makes a `Files` of. It is never written
// in source. Line and Col are the declaration's name's position in the
// synthesized band.
type EmbeddedFiles struct {
	SpanCarrier
	Files []EmbeddedFile
	Line  int
	Col   int
}

func (*EmbeddedFiles) NodeType() string { return "EmbeddedFiles" }
func (n *EmbeddedFiles) LineNum() int   { return n.Line }

// EmbeddedFile is one embedded file: its slash-separated path from the
// package root, where its contents are read from (Source: a path on disk,
// or a path in an in-memory program's data files), its size and the
// SHA-256 of its contents in lowercase hex. The front end hashes the file
// and keeps none of it: the program reads the contents when it reads the
// file. Sum is empty when the front end ran without reading contents (the
// language server).
type EmbeddedFile struct {
	Path   string
	Source string
	Size   int64
	Sum    string
}

// Expansion marks a declaration a keyword declaration expanded into: the
// function a `phrase` declares, or the `once` a `noun` names. Keyword is
// the declaration's keyword.
// What the expanding keyword keeps about the declaration (its body, its
// inputs, the span map back to them) is Detail, which this package never
// reads; it is unexported so that no walk of the tree reaches into it.
type Expansion struct {
	Keyword string
	detail  any
}

// NewExpansion is an Expansion for keyword holding detail.
func NewExpansion(keyword string, detail any) *Expansion {
	return &Expansion{Keyword: keyword, detail: detail}
}

// Detail is what the expanding keyword keeps.
func (e *Expansion) Detail() any {
	if e == nil {
		return nil
	}
	return e.detail
}

// ---------------------------------------------------------------------------
// Functions
// ---------------------------------------------------------------------------

// Param represents a function parameter with optional type annotation and default.
type Param struct {
	Name           string
	Destructure    Node     // non-nil for destructuring params: pattern node (TuplePattern, StructPattern, etc.)
	TypeAnnotation TypeExpr // structured type annotation, nil if absent
	Default        Node     // default value expression, nil if absent
	// TypeOnly marks a parameter written as its type alone,
	// `fn stats(Request)` or `fn f(Vector<Int>)`: a pattern head with
	// nothing after it, or a type no pattern is spelled as, either naming
	// the parameter's type, which binds nothing. It takes a value of that
	// type as `_: Request` does, so Name is "_" and TypeAnnotation is the
	// type; the formatter writes the type alone back.
	TypeOnly bool
	// Comments holds the comments around the parameter in its list.
	Comments ItemComments
	Line     int
	Col      int
}

// FuncDef defines a named function.
type FuncDef struct {
	TriviaCarrier
	SpanCarrier
	AttachedTests []AttachedTest // prompt tests attached to this declaration
	Decorators    []Decorator    // always nil: source has no decorators, and the derive lowering decorates types only
	Name          string
	Visibility    Visibility
	// Export marks an `export fn`: a top-level function a host calls by
	// name, with its arguments and result crossing as JSON. ExportLine and
	// ExportCol are the `export` keyword's position.
	Export          bool
	ExportLine      int
	ExportCol       int
	TypeParams      []TypeParam
	Params          []Param
	ParamsEndTrivia []Trivia // the comments in a parameter list with no parameter, `f( // why` then `)`
	ReturnTypeExpr  TypeExpr // structured return type annotation, nil if absent
	WhereClauses    []WhereConstraint
	Body            *Block
	Doc             string
	// AutoSynth marks an `impl Debug` synthesized by the universal-default
	// Debug pass (SynthesizeUniversalDebug → synthesizeAutoDebug), as opposed
	// to a hand-written `impl` or an explicit `@derive`. It lets the coherence
	// check resolve a `(Debug, T)` clash by precedence
	// — an explicit impl always wins over the auto one — so a type whose Debug
	// impl lives in a different file than its declaration doesn't collide with
	// the auto impl the per-file synthesis pass would otherwise emit.
	AutoSynth bool
	// Expansion is set on a function a keyword declaration expanded into
	// (KeywordDecl): its name and parameters are the declaration's, and its
	// return type and body are positioned in the synthesized band. Nil for
	// every function the source writes.
	Expansion *Expansion
	// ImplIface records the interface this function implements, filled by
	// analysis for items inside `impl Iface for Type { ... }` blocks.
	ImplIface TypeExpr
	// Line is the line of the `fn` keyword and Col the column of the name;
	// FnCol is the keyword's column, which the editor's hover answers on.
	Line  int
	Col   int
	FnCol int
}

func (*FuncDef) NodeType() string { return "FuncDef" }
func (n *FuncDef) LineNum() int   { return n.Line }

// ---------------------------------------------------------------------------
// Extern declarations (runtime-provided)
// ---------------------------------------------------------------------------

// ExternFunc declares a function provided by the runtime — no body.
type ExternFunc struct {
	TriviaCarrier
	SpanCarrier
	Name            string
	Visibility      Visibility
	AttachedTests   []AttachedTest // prompt tests attached to this declaration
	TypeParams      []TypeParam    // explicit `<T, U>` clause after the name; empty for the implicit-only form
	Params          []Param
	ParamsEndTrivia []Trivia // the comments in a parameter list with no parameter, `f( // why` then `)`
	ReturnTypeExpr  TypeExpr // structured return type annotation, nil if absent
	WhereClauses    []WhereConstraint
	Doc             string
	// ImplIface records the interface this extern function implements. Mirrors
	// FuncDef.ImplIface.
	ImplIface      TypeExpr
	Line           int
	Col            int
	DefinitionFile string
	DefinitionLine int
	DefinitionCol  int
	DefinitionSpan int
}

func (*ExternFunc) NodeType() string { return "ExternFunc" }
func (n *ExternFunc) LineNum() int   { return n.Line }

// ImplMethodDecl is an impl-block method item — either a `fn` (*FuncDef) or an
// `host fn` (*ExternFunc). Both can be the concrete target an interface- or
// module-qualified call statically resolves to, so go-to-def / hover navigate
// to the impl's source rather than the abstract interface method. The marker
// keeps Symbol.DispatchImpl honest about which of the two it holds; consumers
// type-switch to read the (Name, Params, …) each exposes.
type ImplMethodDecl interface {
	Node
	isImplMethodDecl()
}

func (*FuncDef) isImplMethodDecl()    {}
func (*ExternFunc) isImplMethodDecl() {}

// ExternType declares a type provided by the runtime: `pub host type
// List<T>`. It has no body; its functions are in `impl` blocks or beside it.
type ExternType struct {
	TriviaCarrier
	SpanCarrier
	Name          string
	Visibility    Visibility
	TypeParams    []TypeParam
	WhereClauses  []WhereConstraint
	AttachedTests []AttachedTest // prompt tests attached to this declaration
	Decorators    []Decorator    // `derive` decorators the derive lowering adds; nil when none
	// Items are the type's own functions and `once`s, written in its body.
	// Mirrors StructDef.Items.
	Items []Node
	// EndTrivia holds the comments and blank lines between the body's last
	// item and its `end`. Mirrors StructDef.EndTrivia.
	EndTrivia      []Trivia
	Doc            string
	Line           int
	Col            int
	DefinitionFile string
	DefinitionLine int
	DefinitionCol  int
	DefinitionSpan int
}

func (*ExternType) NodeType() string { return "ExternType" }
func (n *ExternType) LineNum() int   { return n.Line }

// Lambda is an anonymous function: { params -> body }
type Lambda struct {
	TriviaCarrier
	SpanCarrier
	Params  []Param
	Body    *Block
	Line    int
	Col     int
	EndLine int // one past the last token of the body; for ScopeAt span (fixes synthesized single-expr Body.EndLine == 0)
	EndCol  int
	// ArrowLine and ArrowCol are the position of the `->` that ends the
	// parameters, which the editor's hover answers on.
	ArrowLine int
	ArrowCol  int
}

func (*Lambda) NodeType() string { return "Lambda" }
func (n *Lambda) LineNum() int   { return n.Line }

// Return is a return statement: return expr
type Return struct {
	TriviaCarrier
	SpanCarrier
	Value Node // nil for bare return
	Line  int
	Col   int
}

func (*Return) NodeType() string { return "Return" }
func (n *Return) LineNum() int   { return n.Line }

// Break is a break statement: break [expr]
type Break struct {
	TriviaCarrier
	SpanCarrier
	Value Node // nil for bare break
	Line  int
	Col   int
}

func (*Break) NodeType() string { return "Break" }
func (n *Break) LineNum() int   { return n.Line }

// Continue is a continue statement: continue
//
// Value is an expression written after `continue` on the same line. The
// language gives it no meaning (`continue` takes no value) and the checker
// rejects it; it is parsed so that `continue (i + 1, s)` is an error rather
// than a `continue` followed by an unreachable statement.
type Continue struct {
	TriviaCarrier
	SpanCarrier
	Value Node // nil for a well-formed continue
	Line  int
	Col   int
}

func (*Continue) NodeType() string { return "Continue" }
func (n *Continue) LineNum() int   { return n.Line }

// TryOp is `try expr`, `try parse(text)`: on an Ok or a Some its value is
// the payload, and on an Err or a None the enclosing function, lambda or
// test returns that value. Line and Col are the keyword's position.
//
// Expr is nil for a `try` stage of a pipe, whose operand is the pipe's
// Left: `text |> try parse()` is the pipe `text |> parse()` and then a
// `try` stage, and so is the `try` of `|> try then fn v -> ...`.
type TryOp struct {
	TriviaCarrier
	SpanCarrier
	Expr Node
	Line int
	Col  int
}

func (*TryOp) NodeType() string { return "TryOp" }
func (n *TryOp) LineNum() int   { return n.Line }

// Then is the pipe stage `x |> then fn v -> body`, which applies Lambda to the
// piped value: `(fn v -> body)(x)`, or `x |> then &f(a, &1)`, which applies
// Capture to it. Exactly one of Lambda and Capture is set. It is only ever
// the right operand of a `|>`. Line and Col are the `then` keyword's.
type Then struct {
	TriviaCarrier
	SpanCarrier
	Lambda  *Lambda
	Capture *Capture
	Line    int
	Col     int
}

// Fn is the stage's function: its lambda or its capture.
func (n *Then) Fn() Node {
	if n.Capture != nil {
		return n.Capture
	}
	return n.Lambda
}

func (*Then) NodeType() string { return "Then" }
func (n *Then) LineNum() int   { return n.Line }

// Tap is the pipe stage `x |> tap fn v -> body` (or `x |> tap &f(&1)`, or
// `x |> tap log_it`), which runs Lambda (or Capture, or the function Name
// names) on the piped value for its effect and passes the value on
// unchanged. Exactly one of Lambda, Capture and Name is set, and the
// function returns Unit. Name is a function's name: an *Ident (`log_it`, or
// a local binding holding a function) or a *FieldAccess over one
// (`io.print`, `Log.info`). It is only ever the right operand of a `|>`.
// Line and Col are the `tap` keyword's.
type Tap struct {
	TriviaCarrier
	SpanCarrier
	Lambda  *Lambda
	Capture *Capture
	Name    Node
	Line    int
	Col     int
}

// Fn is the stage's function: its lambda, its capture or its name.
func (n *Tap) Fn() Node {
	if n.Capture != nil {
		return n.Capture
	}
	if n.Name != nil {
		return n.Name
	}
	return n.Lambda
}

func (*Tap) NodeType() string { return "Tap" }
func (n *Tap) LineNum() int   { return n.Line }

// CurrentValue is a bare `..`: the value already at the field or key of an
// update that it is written in. As the spread of an update literal,
// `{.., city: "NYC"}`, `{.., "k" => v}`, `[.., x]` or `[t, ..]`, it is the
// value the literal updates, so `{..user, address: {.., city: "NYC"}}`
// changes only `address.city`; it is then the Spread of a StructLit or the
// head of a Spread of a list, vector, set or map literal. As an operand
// (Operand), `{..user, visits: .. + 1}` or `street: rename(..)`, it is that
// value itself. Either way it belongs to the innermost field or key whose
// value holds it (CurrentValuesOf); the checker decides whether that
// position has a current value.
type CurrentValue struct {
	TriviaCarrier
	SpanCarrier
	// Operand is set for a `..` written where an operand goes, not as the
	// spread of a literal.
	Operand bool
	Line    int
	Col     int
}

func (*CurrentValue) NodeType() string { return "CurrentValue" }
func (n *CurrentValue) LineNum() int   { return n.Line }

// InspectPosition is Inspect over the nodes that belong to the field or key
// of an update whose value is value: every node in it, a lambda's body
// included, except those in the value of a field or key of an update nested
// in it, which belong to that field or key. A nested update is a struct
// literal with a spread (in `{.., street: rename(..)}` the first `..` is
// value's and the one in `rename(..)` is `street`'s), a map literal's
// entries after its first spread, or the literal patch of a `Struct.update`
// call. f is not called for a nested update itself.
func InspectPosition(value Node, f func(Node) bool) {
	var walk func(Node)
	walk = func(n Node) {
		if n == nil {
			return
		}
		Inspect(n, func(n Node) bool {
			switch v := n.(type) {
			case *StructLit:
				if v.Spread == nil {
					break
				}
				walk(v.Spread)
				return false
			case *MapLit:
				if len(v.Spreads) == 0 {
					break
				}
				for _, sp := range v.Spreads {
					walk(sp.Head)
				}
				for i, e := range v.Entries {
					walk(e.Key)
					if i < v.Spreads[0].At {
						walk(e.Value)
					}
				}
				return false
			case *Call:
				patch := StructUpdatePatch(v)
				if patch == nil {
					break
				}
				walk(v.Func)
				for _, arg := range v.Args {
					if na, ok := arg.(*NamedArg); ok {
						arg = na.Value
					}
					if arg != Node(patch) {
						walk(arg)
					}
				}
				return false
			}
			return f(n)
		})
	}
	walk(value)
}

// CurrentValuesOf returns the bare `..`s that belong to the field or key of
// an update whose value is value (InspectPosition): the spread of an update
// literal written there, and each `..` operand in it.
func CurrentValuesOf(value Node) []*CurrentValue {
	var out []*CurrentValue
	InspectPosition(value, func(n Node) bool {
		if cv, ok := n.(*CurrentValue); ok {
			out = append(out, cv)
		}
		return true
	})
	return out
}

// StructUpdatePatch is the literal patch of call when call is
// `Struct.update(original, {...})`: the anonymous brace literal without a
// spread passed to it, positionally or by name. Nil otherwise.
func StructUpdatePatch(call *Call) *StructLit {
	fa, ok := call.Func.(*FieldAccess)
	if !ok || fa.Field == nil || fa.Field.Name != "update" {
		return nil
	}
	if ti, ok := fa.Object.(*TypeIdent); !ok || ti.Name != "Struct" {
		return nil
	}
	for _, arg := range call.Args {
		if na, ok := arg.(*NamedArg); ok {
			arg = na.Value
		}
		if lit, ok := arg.(*StructLit); ok && lit.TypeName == nil && lit.Spread == nil {
			return lit
		}
	}
	return nil
}

// UpdateHole returns the bare `..` of n when n is a literal that updates the
// value at its position: an anonymous struct literal whose spread is a bare
// `..`, or a bracket or anonymous map literal with a bare `..`
// among its spreads. Nil otherwise.
func UpdateHole(n Node) *CurrentValue {
	var spreads []Spread
	switch v := n.(type) {
	case *StructLit:
		if v.TypeName == nil {
			cv, _ := v.Spread.(*CurrentValue)
			return cv
		}
	case *MapLit:
		if v.TypeName == nil {
			spreads = v.Spreads
		}
	case *ListLit:
		spreads = v.Spreads
	}
	for _, s := range spreads {
		if cv, ok := s.Head.(*CurrentValue); ok {
			return cv
		}
	}
	return nil
}

// Placeholder is an `&N` that is one of a partial capture's own arguments:
// `&1` in `&add(1, &1)` and `&connect("h", port: &1)` (Capture.PartialCall).
// The parser writes one in place of the PlaceholderParam it read, so the
// checker and the builder read the call as the partial application it is,
// which takes the callee's parameter types, names and defaults.
type Placeholder struct {
	TriviaCarrier
	SpanCarrier
	// N is the open argument's number: the partial's parameter it is.
	N    int
	Line int
	Col  int
}

func (*Placeholder) NodeType() string { return "Placeholder" }
func (n *Placeholder) LineNum() int   { return n.Line }

// Capture is a function written as `&` and its body (spec §7, *Captures*):
// a call (`&Int.max(&1, 0)`), a parenthesized expression (`&(&1 > 2)`) or a
// literal (`&Point{x: &1, y: 0}`, `&(&1, 0)`, `&[&1]`). Each `&N` in Body
// (a PlaceholderParam, or a Placeholder in a partial capture) is the
// function's parameter N. A call of the function evaluates Body with the
// parameters filled, as the equivalent lambda would. Line and Col are the
// `&`'s.
type Capture struct {
	TriviaCarrier
	SpanCarrier
	Body Node
	Line int
	Col  int
}

func (*Capture) NodeType() string { return "Capture" }
func (n *Capture) LineNum() int   { return n.Line }

// Holes is the parameters the capture's body reads, in the order they are
// written; `&N` stands for parameter N, and one may stand several times. An
// `&N` inside a lambda or another capture in the body is not this one's.
// A partial capture's holes are its call's open arguments (Placeholder).
func (n *Capture) Holes() []Node {
	var holes []Node
	Inspect(n.Body, func(m Node) bool {
		switch m.(type) {
		case *PlaceholderParam, *Placeholder:
			holes = append(holes, m)
		case *Capture, *Lambda:
			return false
		}
		return true
	})
	sort.SliceStable(holes, func(i, j int) bool {
		al, ac := holePos(holes[i])
		bl, bc := holePos(holes[j])
		return al < bl || al == bl && ac < bc
	})
	return holes
}

// HoleNumber is the parameter an `&N` names, either kind.
func HoleNumber(h Node) int {
	switch v := h.(type) {
	case *PlaceholderParam:
		return v.N
	case *Placeholder:
		return v.N
	}
	return 0
}

func holePos(h Node) (int, int) {
	switch v := h.(type) {
	case *PlaceholderParam:
		return v.Line, v.Col
	case *Placeholder:
		return v.Line, v.Col
	}
	return 0, 0
}

// PartialCall is the call a partial capture applies: a capture whose body
// is a call taking each of the capture's `&N` as one of its own arguments,
// positional or named, numbered `&1`, `&2`, ... in the order they are
// written, each once (`&add(1, &1)`, `&connect(&1, port: &2)`). Such a
// capture takes the callee's parameter types, names and defaults. nil for
// any other capture.
func (n *Capture) PartialCall() *Call {
	call, ok := n.Body.(*Call)
	if !ok {
		return nil
	}
	for _, a := range call.Args {
		if na, named := a.(*NamedArg); named {
			a = na.Value
		}
		if _, open := a.(*Placeholder); open {
			return call
		}
	}
	return nil
}

// PlaceholderParam is `&N` in a capture's body: the capture's parameter N.
// One the parser finds outside any capture is the checker's error.
type PlaceholderParam struct {
	TriviaCarrier
	SpanCarrier
	// N is the parameter's number, from 1: `&2` is the function's second
	// parameter.
	N    int
	Line int
	Col  int
}

func (*PlaceholderParam) NodeType() string { return "PlaceholderParam" }
func (n *PlaceholderParam) LineNum() int   { return n.Line }

// NamedArg represents a named argument at a call site: name: expr
type NamedArg struct {
	TriviaCarrier
	SpanCarrier
	Name  string
	Value Node
	Line  int
	Col   int
}

func (*NamedArg) NodeType() string { return "NamedArg" }
func (n *NamedArg) LineNum() int   { return n.Line }

// ---------------------------------------------------------------------------
// Pattern matching
// ---------------------------------------------------------------------------

// Case is a case expression with optional match value.
type Case struct {
	TriviaCarrier
	SpanCarrier
	Value    Node // nil for ad-hoc conditionals
	Branches []CaseBranch
	// StagePrefix is set on a pipe stage written `|> case f() { ... }`:
	// the parser makes `f()` a stage of its own before this subject-less
	// `case`, and the formatter writes the two back as the one stage they
	// were.
	StagePrefix bool
	Line        int
	Col         int
}

func (*Case) NodeType() string { return "Case" }
func (n *Case) LineNum() int   { return n.Line }

// CaseBranch is one branch of a case expression.
// It does NOT implement Node — it's a data struct used inside Case.
// It embeds TriviaCarrier so trivia can attach to the branch itself (for
// formatter-faithful output), without leaking formatter concerns into Pattern/Body.
type CaseBranch struct {
	TriviaCarrier
	SpanCarrier
	Pattern Node // For value matching: literal node, IdentPattern, WildcardPattern
	// For ad-hoc: an expression (the condition)
	Guard Node // when condition, nil if absent
	Body  Node // result expression
	Line  int
	Col   int
	// EndLine/EndCol mark one past the last token of the branch body, for the
	// ScopeAt span of the branch's pattern-binding scope.
	EndLine int
	EndCol  int
}

// WildcardPattern represents _ in a case pattern.
type WildcardPattern struct {
	TriviaCarrier
	SpanCarrier
	Line int
	Col  int
}

func (*WildcardPattern) NodeType() string { return "WildcardPattern" }
func (n *WildcardPattern) LineNum() int   { return n.Line }

// IdentPattern represents an identifier binding in a case pattern.
type IdentPattern struct {
	TriviaCarrier
	SpanCarrier
	Name string
	Line int
	Col  int
}

func (*IdentPattern) NodeType() string { return "IdentPattern" }
func (n *IdentPattern) LineNum() int   { return n.Line }

// AsPattern matches Pattern and also binds the whole matched value to Name:
// `Ok(t) as r`, `Ok(Tx{kind: .Deposit} as t)`. `as` binds looser than any
// other pattern construct, so the name always covers everything to its left
// within the enclosing pattern position. Line/Col are the inner pattern's
// start; NameLine/NameCol are the name's.
type AsPattern struct {
	TriviaCarrier
	SpanCarrier
	Pattern  Node
	Name     string
	NameLine int
	NameCol  int
	Line     int
	Col      int
}

func (*AsPattern) NodeType() string { return "AsPattern" }
func (n *AsPattern) LineNum() int   { return n.Line }

// OrPattern matches when any of its alternatives matches:
// `.Circle{r:} or .Square{r:}`. Every alternative binds the same names at the
// same types, and the names bind from whichever alternative matched. `or`
// binds looser than every pattern construct but `as`, so `A or B as x` names
// the whole value; parentheses group (`(A as a) or (B as a)`). The parser
// flattens a parenthesized `or` among alternatives, so Alternatives never
// holds an OrPattern. Line/Col are the first alternative's start.
type OrPattern struct {
	TriviaCarrier
	SpanCarrier
	Alternatives []Node
	Line         int
	Col          int
}

func (*OrPattern) NodeType() string { return "OrPattern" }
func (n *OrPattern) LineNum() int   { return n.Line }

// WithoutAs returns the pattern an `as` names, looking through every
// AsPattern around it: `Ok(x) as r` is `Ok(x)`. What a pattern matches never
// depends on its `as` names, so a question about matching asks it of this.
func WithoutAs(n Node) Node {
	for {
		a, ok := n.(*AsPattern)
		if !ok || a == nil {
			return n
		}
		n = a.Pattern
	}
}

// EnumPattern matches an enum variant, optionally binding the inner value.
// Simple payload forms (ident binding, wildcard) populate Binding/BindingCol as a fast path.
// Complex nested patterns (tuple destructure, literal, nested variant) populate Payload instead.
// Invariant: at most one of {Binding,Payload} is set.
type EnumPattern struct {
	TriviaCarrier
	SpanCarrier
	Variant    TypeExpr // always present — SimpleType for bare or dotted variant names; SelfType for `self(p)`
	Binding    string   // variable name for inner value, empty for bare or when Payload is set
	BindingCol int      // 1-based column of the binding identifier
	Payload    Node     // nested pattern for destructure (TuplePattern, IntLit, EnumPattern, etc.)
	Line       int
	Col        int
}

func (*EnumPattern) NodeType() string { return "EnumPattern" }
func (n *EnumPattern) LineNum() int   { return n.Line }

// StructPatternField describes one field in a struct pattern.
type StructPatternField struct {
	Name        string // field name
	NameLine    int    // 1-based line of the field name token (0 if unknown)
	NameCol     int    // 1-based column of the field name token
	Binding     string // variable to bind to (same as Name for punning)
	BindingLine int    // 1-based line of the binding identifier
	BindingCol  int    // 1-based column of the binding identifier
	Pattern     Node   // nil for binding, literal node for value matching
	// Comments holds the comments around the field in the pattern.
	Comments ItemComments
}

// StructPattern matches a struct value by type name and field patterns.
// It names every field of the struct it matches, or ends in a bare `..`,
// Rest, which leaves the fields it does not name unmatched (spec §10
// *Struct Destructuring*).
type StructPattern struct {
	TriviaCarrier
	SpanCarrier
	TypeName TypeExpr // nil for anonymous struct patterns
	Fields   []StructPatternField
	// Rest is the trailing `..`; RestLine and RestCol are its position, and
	// RestComments the comments around it, as a field's are.
	Rest         bool
	RestLine     int
	RestCol      int
	RestComments ItemComments
	Line         int
	Col          int
}

func (*StructPattern) NodeType() string { return "StructPattern" }
func (n *StructPattern) LineNum() int   { return n.Line }

// TuplePattern matches a tuple value in a case branch: (pattern, pattern, ...)
//
// Flat is true when the parser read the comma list of a payload written
// without the tuple's own `(...)`: `.Pos(a, b)` takes apart a variant whose
// payload is a tuple, as `.Pos(1, 2)` builds one, and `Pair(a, b)` a
// distinct type over a tuple, as `Pair(1, "x")` builds one. The patterns sit
// directly inside the variant's or type's parentheses.
type TuplePattern struct {
	TriviaCarrier
	SpanCarrier
	Patterns []Node // each can be a literal, IdentPattern, WildcardPattern
	Flat     bool
	Line     int
	Col      int
}

func (*TuplePattern) NodeType() string { return "TuplePattern" }
func (n *TuplePattern) LineNum() int   { return n.Line }

// ListPattern is a bracket pattern: [], [a], [a, b], [head, ..tail],
// [a, b, ..rest], [first, .., last], [first, ..mid, last]. It takes apart
// the collection its subject is (Kind, analyzer-filled): a List or a
// Vector by position, from either end, or a Set by membership.
//
// Heads are the element patterns before the `..` and Tails those after it.
// Without a spread the collection has exactly len(Heads) elements; with
// one, at least len(Heads)+len(Tails), and TailSpread matches the
// collection of the elements between them. When Tails is not empty, or the
// subject is a Vector or a Set, TailSpread is an *IdentPattern or a
// *WildcardPattern.
//
// Over a Set, each head is a constant the set must contain, and the `..`
// comes last: `["admin", ..rest]`.
//
// TypeName is non-nil for a pattern that names a type built on the
// collection: a distinct type over one (`Path[a, ..]`) or a variant whose
// payload is one (`.Items[x]`).
type ListPattern struct {
	TriviaCarrier
	SpanCarrier
	TypeName   TypeExpr // nil for an unnamed pattern
	Heads      []Node   // fixed element patterns before ..
	TailSpread Node     // pattern after .., nil if no spread (exact-length match)
	Tails      []Node   // element patterns after the `..`; empty without one
	// BareRest is true for a `..` written with no pattern after it
	// (`[first, ..]`), which ignores the rest: TailSpread is
	// then the wildcard at the `..`, and the formatter writes the `..` alone.
	BareRest bool
	// SpreadLine / SpreadCol are the position of the `..` token, 0 without
	// one.
	SpreadLine int
	SpreadCol  int
	// Kind is analyzer-filled: the collection the subject is.
	Kind SeqKind
	// EndTrivia holds trailing comments / blank lines between the last
	// head pattern and the closing `]`. Mirrors ListLit.EndTrivia.
	EndTrivia []Trivia
	Line      int
	Col       int
}

func (*ListPattern) NodeType() string { return "ListPattern" }
func (n *ListPattern) LineNum() int   { return n.Line }

// Rest is the name or `_` after the pattern's `..`, nil for a bare `..`
// or none.
func (n *ListPattern) Rest() Node {
	if n.BareRest {
		return nil
	}
	return n.TailSpread
}

// MapPatternEntry is one key => pattern pair in a map pattern.
type MapPatternEntry struct {
	Key     Node // literal key: IntLit, FloatLit, StringLit
	Pattern Node // value pattern: IdentPattern, WildcardPattern, literal, nested
}

// MapPattern matches a map in a case branch: {"key" => val, 0 => x}, or
// `{}`, which matches every map. Matching is partial — extra keys in the
// map are ignored.
//
// TypeName is non-nil for a map pattern that names a type built on a map,
// `Kvs{"a" => v}` or `.Obj{"k" => v}`. nil for `{...}`.
type MapPattern struct {
	TriviaCarrier
	SpanCarrier
	TypeName TypeExpr // nil for anonymous map patterns
	Entries  []MapPatternEntry
	// EndTrivia holds trailing comments / blank lines between the last
	// entry and the closing `}`. Mirrors MapLit.EndTrivia.
	EndTrivia []Trivia
	Line      int
	Col       int
}

func (*MapPattern) NodeType() string { return "MapPattern" }
func (n *MapPattern) LineNum() int   { return n.Line }
