package format

import (
	"fmt"
	"math/big"
	"reflect"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/token"
)

// SameMeaning reports how formatted, the formatter's output for src, means
// something other than src, or nil when it does not. formatted must parse,
// and its syntax tree must equal src's once src's is put in the order Format
// writes it in (imports combined and sorted, type body items ordered, a body
// that is one block flattened, a tail `return` dropped, a parameter's
// self-typing annotation dropped), and an arm's body that is a block of one
// expression, jump or assertion is that node in both (unwrapArmBodies).
// Positions, comment
// placement, blank lines and parentheses are ignored, and so is the other
// spelling of a parenthesized name in a pattern (bindGroupedNames). Comment
// text is not: both texts must hold the same comments and doc comments. A
// comment line with no text, `//` or `///`, is layout, as a blank line is:
// the formatter writes a doc comment's trailing blank lines as `//` and drops
// a doc comment that is only blank lines.
//
// It is the property `nomi fmt` is held to; vmhost's format_meaning_test.go
// checks it over the corpus, generated programs and their layout variants.
func SameMeaning(src, formatted string) error {
	orig, err := parser.Parse(lexer.Lex(src))
	if err != nil {
		return fmt.Errorf("the source does not parse: %v", err)
	}
	orig = normalizeImportLayout(orig)
	normalizeBodies(orig)
	stripSelfTypingAnnotations(orig)
	orig = canonicalTypeBodies(collapseSingleEntryBlocks(orig))
	out, err := parser.Parse(lexer.Lex(formatted))
	if err != nil {
		return fmt.Errorf("the formatted text does not parse: %v", err)
	}
	unwrapArmBodies(reflect.ValueOf(orig), map[uintptr]bool{})
	unwrapArmBodies(reflect.ValueOf(out), map[uintptr]bool{})
	bindGroupedNames(reflect.ValueOf(orig))
	bindGroupedNames(reflect.ValueOf(out))
	nameImportSegments(reflect.ValueOf(orig))
	nameImportSegments(reflect.ValueOf(out))
	if path, ok := equalAST(reflect.ValueOf(orig), reflect.ValueOf(out), "file"); !ok {
		return fmt.Errorf("the syntax tree changed at %s", path)
	}
	if changed := changedComments(src, formatted); changed != "" {
		return fmt.Errorf("the comments changed: %s", changed)
	}
	return nil
}

// changedComments describes each comment or doc comment src has and
// formatted does not, with the code tokens around it, and each formatted
// has and src does not. Comments compare by text, trimmed of trailing
// space.
func changedComments(src, formatted string) string {
	have := map[string]int{}
	for _, c := range comments(formatted) {
		have[c.text]++
	}
	var out []string
	for _, c := range comments(src) {
		if have[c.text] > 0 {
			have[c.text]--
			continue
		}
		out = append(out, fmt.Sprintf("lost %q after `%s` and before `%s`", c.text, c.before, c.after))
	}
	var added []string
	for text, n := range have {
		for ; n > 0; n-- {
			added = append(added, fmt.Sprintf("added %q", text))
		}
	}
	sort.Strings(added)
	return strings.Join(append(out, added...), "; ")
}

type comment struct {
	text, before, after string
}

// comments are src's comments and doc comments that hold text, in order,
// each with the lexemes of the code tokens before and after it.
func comments(src string) []comment {
	toks := lexer.Lex(src)
	code := func(i, step int) string {
		for ; i >= 0 && i < len(toks); i += step {
			switch toks[i].Type {
			case token.COMMENT, token.DOC_COMMENT, token.NEWLINE, token.BLANK_LINE:
				continue
			case token.EOF:
				return "end of file"
			}
			return toks[i].Lexeme
		}
		return "start of file"
	}
	var out []comment
	for i, tok := range toks {
		var text string
		switch tok.Type {
		case token.COMMENT:
			text = strings.TrimRight(tok.Lexeme, " \t\r")
			if text == "//" {
				continue
			}
		case token.DOC_COMMENT:
			if strings.TrimSpace(tok.Lexeme) == "" {
				continue
			}
			// A doc comment's text is what follows `///` and the one
			// space after it, if any (collectDocComments): `///0` and
			// `/// 0` document the same text, and the formatter writes
			// the second.
			text = "///" + strings.TrimPrefix(strings.TrimRight(tok.Lexeme, " \t\r"), " ")
		default:
			continue
		}
		out = append(out, comment{text: text, before: code(i-1, -1), after: code(i+1, 1)})
	}
	return out
}

// canonicalTypeBodies orders each top-level type's body items as the
// formatter writes them.
func canonicalTypeBodies(nodes []ast.Node) []ast.Node {
	for _, n := range nodes {
		canonicalTypeBody(n)
	}
	return nodes
}

func canonicalTypeBody(n ast.Node) {
	order := func(items []ast.Node) []ast.Node {
		items = orderTypeBodyItems(items)
		for _, item := range items {
			canonicalTypeBody(item)
		}
		return items
	}
	switch v := n.(type) {
	case *ast.StructDef:
		v.Items = order(v.Items)
	case *ast.EnumDef:
		v.Items = order(v.Items)
	case *ast.TypeDef:
		v.Items = order(v.Items)
	case *ast.ExternType:
		v.Items = order(v.Items)
	}
}

// astSkipFields are the struct fields SameMeaning does not compare, beside
// every ast.Trivia and []ast.Trivia field: source positions and doc text (whose text
// changedComments compares instead).
// Any field named ...Line, ...Col or ...Span is skipped as well.
var astSkipFields = map[string]bool{
	// Embedded trivia carrier (leading/trailing comments and blank lines).
	"TriviaCarrier": true,
	// `clock` keeps its trivia directly on TestDecl because it is not a
	// standalone AST node.
	"ClockLeading":  true,
	"ClockTrailing": true,
	// Source-shape flag for import selector braces. `path: A, B` and
	// `path.{A, B}` parse with different Braced values but bind the same names.
	"Braced": true,
	// Doc-comment text attached to declarations.
	"Doc": true,
	// An empty `{}` body on an ExternType or TypeDef is no body; the
	// formatter drops the braces. A body with items compares by its Items.
	"HasBody": true,
	// An `if` written inline or across lines with `end`: the same branches.
	"Inline": true,
}

func astSkipField(name string) bool {
	return astSkipFields[name] ||
		strings.HasSuffix(name, "Line") ||
		strings.HasSuffix(name, "Col") ||
		strings.HasSuffix(name, "Span")
}

// bindGroupedNames rewrites, in place, a variant or struct field pattern
// whose payload is a parenthesized name, `Some((n))` or `{x: (n)}`, to the
// binding the parser builds for `Some(n)` and `{x: n}`. The two bind the
// same name to the same value; the formatter writes the second.
func bindGroupedNames(v reflect.Value) {
	switch v.Kind() {
	case reflect.Interface, reflect.Ptr:
		if !v.IsNil() {
			bindGroupedName(v.Interface())
			bindGroupedNames(v.Elem())
		}
	case reflect.Struct:
		if v.CanAddr() && v.CanInterface() {
			bindGroupedName(v.Addr().Interface())
		}
		for i := 0; i < v.NumField(); i++ {
			// An unexported field (ast.ImplBlock's withheld parts) is
			// analysis state, not source the formatter writes.
			if !v.Type().Field(i).IsExported() {
				continue
			}
			bindGroupedNames(v.Field(i))
		}
	case reflect.Slice, reflect.Array:
		for i := 0; i < v.Len(); i++ {
			if e := v.Index(i); e.Kind() == reflect.Interface && e.CanSet() && !e.IsNil() {
				if pb, ok := e.Interface().(*ast.PatternBinding); ok && pb.Else == nil {
					// `(a) = v` is the binding `a = v`, and `(_) = v`
					// is `_ = v`.
					switch id := pb.Pattern.(type) {
					case *ast.IdentPattern:
						e.Set(reflect.ValueOf(&ast.Binding{Name: id.Name, Value: pb.Value}))
					case *ast.WildcardPattern:
						e.Set(reflect.ValueOf(&ast.Binding{Name: "_", Value: pb.Value}))
					}
				}
			}
			bindGroupedNames(v.Index(i))
		}
	case reflect.Map:
		for _, k := range v.MapKeys() {
			bindGroupedNames(v.MapIndex(k))
		}
	}
}

// unwrapArmBodies rewrites, in place, every `case` or binding `else` arm
// whose body is a block of one expression, jump or assertion to that node. `p -> e` and `p ->` with e on the line below are the same arm; the
// parser keeps the block for the second when e carries a comment
// (parser.singleBody), so that the comment has a statement to sit on, and
// the formatter moves a body below its `->` when the arms break. The
// comments themselves are compared by changedComments.
func unwrapArmBodies(v reflect.Value, seen map[uintptr]bool) {
	switch v.Kind() {
	case reflect.Interface:
		if !v.IsNil() {
			unwrapArmBodies(v.Elem(), seen)
		}
	case reflect.Ptr:
		if v.IsNil() || seen[v.Pointer()] {
			return
		}
		seen[v.Pointer()] = true
		unwrapArmBodies(v.Elem(), seen)
	case reflect.Struct:
		if v.Type() == caseBranchType && v.CanAddr() {
			br := v.Addr().Interface().(*ast.CaseBranch)
			br.Body = armBodyExpr(br.Body)
		}
		for i := 0; i < v.NumField(); i++ {
			unwrapArmBodies(v.Field(i), seen)
		}
	case reflect.Slice, reflect.Array:
		for i := 0; i < v.Len(); i++ {
			unwrapArmBodies(v.Index(i), seen)
		}
	}
}

// armBodyExpr is body's one expression, jump or assertion when body is a
// block of only that, and body otherwise. A block holding a `begin` block stays: the
// inner block is the body's statement, not the body.
func armBodyExpr(body ast.Node) ast.Node {
	b, ok := body.(*ast.Block)
	if !ok || b == nil || len(b.Stmts) != 1 {
		return body
	}
	switch s := b.Stmts[0].(type) {
	case *ast.ExprStmt:
		if _, isBlock := s.Expr.(*ast.Block); isBlock {
			return body
		}
		return s.Expr
	case *ast.Break, *ast.Continue, *ast.Return, *ast.Assertion:
		// An `assert` on the `->`'s line is an expression, and on its own
		// line a statement: the same node either way.
		return s
	}
	return body
}

// nameImportSegments rewrites, in place, each path segment of every import
// in the tree, at any depth, to an Ident of its name: `import "Mod"` and
// `import Mod` name the same file, though the quoted one parses as an Ident
// and the other as a TypeIdent. The parser records where the file path ends
// (FileSegments) before this runs, so the split still compares.
func nameImportSegments(v reflect.Value) {
	switch v.Kind() {
	case reflect.Interface, reflect.Ptr:
		if v.IsNil() {
			return
		}
		if n, ok := v.Interface().(*ast.ImportStmt); ok {
			for i, seg := range n.ModulePath {
				n.ModulePath[i] = &ast.Ident{Name: ast.ImportNodeName(seg)}
			}
			return
		}
		nameImportSegments(v.Elem())
	case reflect.Struct:
		for i := 0; i < v.NumField(); i++ {
			nameImportSegments(v.Field(i))
		}
	case reflect.Slice, reflect.Array:
		for i := 0; i < v.Len(); i++ {
			nameImportSegments(v.Index(i))
		}
	case reflect.Map:
		for _, k := range v.MapKeys() {
			nameImportSegments(v.MapIndex(k))
		}
	}
}

func bindGroupedName(n any) {
	switch n := n.(type) {
	case *ast.AttachedTest:
		// A trailing empty `//!` prompt line and a bare `//` after the test
		// both only end the prompt; the formatter writes the second. So does
		// an empty `///` with no doc text after it, which the formatter
		// writes as `//` (attachedTestAfterItemIsTrailingDocBlank).
		n.TrailingPromptBlanks = 0
		kept := n.After[:0]
		for i, a := range n.After {
			if !a.IsDoc && strings.TrimSpace(strings.TrimPrefix(a.Trivia.Text, "//")) == "" {
				continue
			}
			if a.IsDoc && a.Doc == "" && attachedTestAfterItemIsTrailingDocBlank(n.After, i) {
				continue
			}
			kept = append(kept, a)
		}
		n.After = kept
	case *ast.EnumPattern:
		if id, ok := n.Payload.(*ast.IdentPattern); ok && n.Binding == "" {
			n.Binding, n.Payload = id.Name, nil
		}
	case *ast.StructPatternField:
		if id, ok := n.Pattern.(*ast.IdentPattern); ok && n.Binding == "" {
			n.Binding, n.Pattern = id.Name, nil
		}
	}
}

var groupedType = reflect.TypeOf(&ast.GroupedExpr{})

// triviaType is the type of every field that holds comments and blank
// lines (Leading, Trailing, EndTrivia, LeadingComments, ...), whose
// placement SameMeaning ignores. oneTriviaType is a field that holds one,
// an AttachedTestAfter's comment line between `//!` prompts. A comment's
// text is compared by changedComments, trimmed of trailing space as the
// renderer trims every line it writes.
var (
	triviaType    = reflect.TypeOf([]ast.Trivia(nil))
	oneTriviaType = reflect.TypeOf(ast.Trivia{})
)

func isGrouped(v reflect.Value) bool {
	if v.Kind() == reflect.Interface && !v.IsNil() {
		v = v.Elem()
	}
	return v.IsValid() && v.Type() == groupedType
}

// unwrapped is the pipe stage v without a `!` written against it, whose
// Unwrap holds the stage.
func unwrapped(v reflect.Value) reflect.Value {
	e := v
	if e.Kind() == reflect.Interface && !e.IsNil() {
		e = e.Elem()
	}
	if e.IsValid() && e.Type() == reflect.TypeOf(&ast.Unwrap{}) {
		return e.Elem().FieldByName("Expr")
	}
	return v
}

// stageEndsInOpenLambda reports whether the pipe stage v, without its
// parentheses, ends in a lambda's bare body (endsInOpenLambda).
func stageEndsInOpenLambda(v reflect.Value) bool {
	v = ungrouped(v)
	if !v.IsValid() || (v.Kind() == reflect.Interface && v.IsNil()) {
		return false
	}
	n, ok := v.Interface().(ast.Node)
	return ok && endsInOpenLambda(n)
}

// ungrouped is v without the GroupedExprs around it.
func ungrouped(v reflect.Value) reflect.Value {
	for {
		e := v
		if e.Kind() == reflect.Interface && !e.IsNil() {
			e = e.Elem()
		}
		if e.Type() != groupedType || e.IsNil() {
			return v
		}
		v = reflect.ValueOf(e.Interface().(*ast.GroupedExpr).Expr)
		if !v.IsValid() {
			return v
		}
	}
}

var bigIntType = reflect.TypeOf((*big.Int)(nil))

// equalAST compares two syntax trees, skipping astSkipFields. When they
// differ, path names the first difference.
func equalAST(a, b reflect.Value, path string) (string, bool) {
	if !a.IsValid() || !b.IsValid() {
		return path, a.IsValid() == b.IsValid()
	}
	// Parentheses are transparent to the checker and to evaluation; the
	// formatter drops them around atoms and adds them where they show
	// structure. The tree inside them is what is compared.
	a, b = ungrouped(a), ungrouped(b)
	if a.IsValid() && a.Kind() == reflect.Interface && !a.IsNil() {
		a = a.Elem()
	}
	if b.IsValid() && b.Kind() == reflect.Interface && !b.IsNil() {
		b = b.Elem()
	}
	if !a.IsValid() || !b.IsValid() {
		return path, a.IsValid() == b.IsValid()
	}
	if a.Type() != b.Type() {
		return fmt.Sprintf("%s: %s became %s", path, a.Type(), b.Type()), false
	}
	if a.Type() == bigIntType {
		// An Int literal past int64's range (ast.IntLit.Big): its value, not
		// its unexported words.
		x, y := a.Interface().(*big.Int), b.Interface().(*big.Int)
		if (x == nil) != (y == nil) || (x != nil && x.Cmp(y) != 0) {
			return fmt.Sprintf("%s: %v became %v", path, x, y), false
		}
		return "", true
	}
	switch a.Kind() {
	case reflect.Interface, reflect.Ptr:
		if a.IsNil() || b.IsNil() {
			if a.IsNil() == b.IsNil() {
				return "", true
			}
			return fmt.Sprintf("%s: nil on one side only", path), false
		}
		return equalAST(a.Elem(), b.Elem(), path)
	case reflect.Struct:
		t := a.Type()
		for i := 0; i < a.NumField(); i++ {
			name := t.Field(i).Name
			// An unexported field is analysis state (an `Html` literal's
			// expansion), never source.
			if !t.Field(i).IsExported() || astSkipField(name) || t.Field(i).Type == triviaType || t.Field(i).Type == oneTriviaType {
				continue
			}
			// A destructured parameter's synthesized name, `__destr_N`,
			// carries the column of its opening delimiter. Its Destructure
			// field holds the pattern.
			// A positional struct literal value's Source is its text as
			// written, for an error message; its Value holds what it means.
			if t == reflect.TypeOf(ast.StructFieldVal{}) && name == "Source" {
				continue
			}
			// A string literal's Source is its text as written, for a
			// warning's help; its Value and Parts hold what it means.
			if (t == reflect.TypeOf(ast.StringLit{}) || t == reflect.TypeOf(ast.StringInterp{})) && name == "Source" {
				continue
			}
			if t == reflect.TypeOf(ast.Param{}) && name == "Name" &&
				strings.HasPrefix(a.Field(i).String(), "__destr_") && strings.HasPrefix(b.Field(i).String(), "__destr_") {
				continue
			}
			// Parentheses around a pipe stage are not transparent:
			// `x |> (f())` pipes x into the value f() returns. Around a
			// stage that ends in a lambda's bare body they are, since such
			// a stage is a value either way; the formatter adds them when
			// another stage follows (emitStage).
			if t == reflect.TypeOf(ast.Binary{}) && name == "Right" && a.FieldByName("Op").String() == "|>" &&
				isGrouped(unwrapped(a.Field(i))) != isGrouped(unwrapped(b.Field(i))) && !stageEndsInOpenLambda(a.Field(i)) {
				return path + ".Binary.Right: a pipe stage's parentheses changed", false
			}
			if p, ok := equalAST(a.Field(i), b.Field(i), path+"."+t.Name()+"."+name); !ok {
				return p, false
			}
		}
		return "", true
	case reflect.Slice, reflect.Array:
		if a.Len() != b.Len() {
			return fmt.Sprintf("%s: %d elements became %d", path, a.Len(), b.Len()), false
		}
		for i := 0; i < a.Len(); i++ {
			if p, ok := equalAST(a.Index(i), b.Index(i), fmt.Sprintf("%s[%d]", path, i)); !ok {
				return p, false
			}
		}
		return "", true
	case reflect.Map:
		if a.Len() != b.Len() {
			return fmt.Sprintf("%s: %d entries became %d", path, a.Len(), b.Len()), false
		}
		for _, k := range a.MapKeys() {
			if p, ok := equalAST(a.MapIndex(k), b.MapIndex(k), fmt.Sprintf("%s[%v]", path, k)); !ok {
				return p, false
			}
		}
		return "", true
	default:
		if !reflect.DeepEqual(a.Interface(), b.Interface()) {
			return fmt.Sprintf("%s: %#v became %#v", path, a.Interface(), b.Interface()), false
		}
		return "", true
	}
}
