package analysis

import (
	"fmt"
	"strconv"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
)

// A number literal takes the number type expected where it is written (the
// spec's "Number literals by position"). An integer literal is an Int, and a
// Byte, a Float or a Decimal where one is expected; a float literal is a
// Float, and a Decimal where one is expected; a decimal literal is always a
// Decimal. A position expects a type in an annotated binding or `once`, an
// argument or a default, a struct field, a function's result, an element of
// a collection or tuple literal whose type is expected, a generic
// constructor's payload whose result is expected (`Some(0x81)` as an
// `Option<Byte>`), each branch of an `if` or `case` whose value is expected,
// an arm pattern over a value of the type, and the other operand of a binary
// operator (`b &&& 0x7F`, `n * 2`, `n == 2`) or of an operator interface's
// function called by name (`Divide.divide(n, 4)`, `Add.add<Float>(1, 2)`).
// The expected type also reaches
// every literal of arithmetic written with literals alone (literalArithmetic):
// where a Float is expected, `7 / 2` divides two Floats. With nothing
// expected, such literals take the type of the least flexible of them
// (literalForm): `1 + 2.5` adds two Floats. Only a literal takes
// its type from the position; a value of one number type never becomes
// another.
//
// A literal is held to the type it takes (checkNumberLiteral): a Byte to 0
// to 255, a Float to whole numbers it holds exactly, and a Decimal to a
// literal with no exponent. A Decimal is built from the literal's text, so
// its text sets its scale, as a decimal literal's does: `1.50` where a
// Decimal is expected has scale 2. The checker records the type in
// ExprTypes, on the literal itself, and internal/irbuild lowers the literal
// at the recorded type.

// literalNumberType is t when it is a number type a literal takes from its
// position, other than the Int an integer literal is by default: Byte, Float
// or Decimal. Nil otherwise.
func literalNumberType(t Type) Type {
	if t == nil {
		return nil
	}
	switch r := resolveTypeVar(t); r {
	case TypeByte, TypeFloat, TypeDecimal:
		return r
	}
	return nil
}

// literalTakes reports whether the number literal lit becomes a value of t,
// a literalNumberType other than its own: an integer literal becomes any of
// them, a float literal a Decimal, and a decimal literal, always a Decimal,
// none.
func literalTakes(lit ast.Node, t Type) bool {
	switch lit.(type) {
	case *ast.IntLit:
		return true
	case *ast.FloatLit:
		return t == TypeDecimal
	}
	return false
}

// LiteralTakesType is the number type the literal lit takes from a position
// that gives it t, a subtype at its base: Byte, Float or Decimal when lit
// becomes a value of it (literalTakes), and nil when t is lit's own type or
// no type a literal takes. internal/irbuild lowers lit at it, given the
// type the checker recorded for lit.
func LiteralTakesType(lit ast.Node, t Type) Type {
	lt := literalNumberType(SubtypeBase(t))
	if lt == nil || !literalTakes(lit, lt) {
		return nil
	}
	return lt
}

// literalInType reports whether ty is, or holds at any depth, a type a
// literal takes from its position (literalNumberType), as enumInType looks
// for an enum. A subtype counts as its base.
func literalInType(ty Type) bool {
	return typeHolds(eraseSubtypes(ty, 0), func(t Type) bool { return literalNumberType(t) != nil })
}

// literalArithmetic reports whether n is written with number literals alone:
// a literal, one in parentheses or under unary minus, or two such joined by
// an arithmetic or bitwise operator (`7 / 2`, `-(1 + 2)`). A type expected of
// it is expected of each literal in it.
func literalArithmetic(n ast.Node) bool {
	switch v := n.(type) {
	case *ast.IntLit, *ast.FloatLit, *ast.DecimalLit:
		return true
	case *ast.GroupedExpr:
		return literalArithmetic(v.Expr)
	case *ast.Unary:
		return v.Op == "-" && literalArithmetic(v.Right)
	case *ast.Binary:
		_, isOp := operatorInterfaceForOp(v.Op)
		return isOp && literalArithmetic(v.Left) && literalArithmetic(v.Right)
	}
	return false
}

// literalExpected is the type expected of the literals in n, the operand of
// an operator whose own expected type is expected: that type's base when it
// is one a literal takes (literalNumberType) and n is written with literals
// alone (literalArithmetic). Nil otherwise, and n is checked on its own.
func literalExpected(n ast.Node, expected Type) Type {
	if expected == nil || !literalArithmetic(n) {
		return nil
	}
	return literalNumberType(SubtypeBase(expected))
}

// literalForm is the type of the least flexible literal in n, an expression
// written with literals alone (literalArithmetic): Decimal when it holds a
// decimal literal, Float when it holds a float literal and no decimal one,
// and nil when every literal is an integer one. The literals of an operator
// with nothing expected of it take that type, as a literal beside a value
// takes the value's: an integer literal beside a float or decimal literal
// becomes one, and a float literal beside a decimal literal a Decimal, so
// `1 + 2.5` adds two Floats and `1d / 3` divides two Decimals, while
// `7 / 2` keeps its Ints.
func literalForm(n ast.Node) Type {
	switch v := n.(type) {
	case *ast.FloatLit:
		return TypeFloat
	case *ast.DecimalLit:
		return TypeDecimal
	case *ast.GroupedExpr:
		return literalForm(v.Expr)
	case *ast.Unary:
		return literalForm(v.Right)
	case *ast.Binary:
		left, right := literalForm(v.Left), literalForm(v.Right)
		if left == TypeDecimal || right == TypeDecimal {
			return TypeDecimal
		}
		if left != nil {
			return left
		}
		return right
	}
	return nil
}

// holdsNumberLiteral reports whether n is written with number literals alone
// (literalArithmetic), or is a collection, tuple or map literal or a call's
// argument list with such a part: an expression a type with Byte, Float or
// Decimal in it can change, `[0x81, 0x00]` against `List<Byte>` or `Some(2)`
// against `Option<Float>`.
func holdsNumberLiteral(n ast.Node) bool {
	if literalArithmetic(n) {
		return true
	}
	switch v := ungroupExpr(n).(type) {
	case *ast.NamedArg:
		return holdsNumberLiteral(v.Value)
	case *ast.ListLit:
		return v.TypeName == nil && anyHoldsNumberLiteral(v.Items)
	case *ast.TupleLit:
		return anyHoldsNumberLiteral(v.Items)
	case *ast.MapLit:
		if v.TypeName != nil {
			return false
		}
		for _, e := range v.Entries {
			if holdsNumberLiteral(e.Key) || holdsNumberLiteral(e.Value) {
				return true
			}
		}
	case *ast.Call:
		return anyHoldsNumberLiteral(v.Args)
	}
	return false
}

func anyHoldsNumberLiteral(items []ast.Node) bool {
	for _, item := range items {
		if holdsNumberLiteral(item) {
			return true
		}
	}
	return false
}

// numberLiteralsTakeExpected reports whether a call's arguments hold a
// number literal that the expected type, which has Byte, Float or Decimal in
// it, would give a type: `Some(0x81)` expected to be an `Option<Byte>`. The
// call seeds its type parameters from the expected type, tentatively, as it
// does for a dot-leading variant.
func numberLiteralsTakeExpected(args []ast.Node, expected Type) bool {
	return literalInType(expected) && anyHoldsNumberLiteral(args)
}

// unsolvedExpected reports whether expected says nothing yet: none, or an
// inference variable or type parameter not yet solved.
func unsolvedExpected(expected Type) bool {
	switch resolveTypeVar(expected).(type) {
	case nil, *TypeVar, *TypeParam_:
		return true
	}
	return false
}

// intLiteralText is how a diagnostic spells the literal.
func intLiteralText(n *ast.IntLit) string {
	if n.Lexeme != "" {
		return n.Lexeme
	}
	return n.Decimal()
}

// floatLiteralText is how a diagnostic spells the literal, and the text a
// Decimal is built from.
func floatLiteralText(n *ast.FloatLit) string {
	if n.Lexeme != "" {
		return n.Lexeme
	}
	return strconv.FormatFloat(n.Value, 'f', -1, 64)
}

// numberText is how a diagnostic spells the number literal lit.
func numberText(lit ast.Node) string {
	switch n := lit.(type) {
	case *ast.IntLit:
		return intLiteralText(n)
	case *ast.FloatLit:
		return floatLiteralText(n)
	case *ast.DecimalLit:
		return n.Lexeme
	}
	return ""
}

// byteRangeMessage is the error for a literal that is not a Byte value.
func byteRangeMessage(text string) string {
	return fmt.Sprintf("`%s` does not fit in a Byte (0 to 255)", text)
}

// literalMisfit is the error for the number literal lit, unsigned, as a
// value of t, the type it takes (literalTakes), or "" when t holds it: a
// Byte outside 0 to 255, a whole number no Float holds exactly, a Decimal
// written with an exponent.
func literalMisfit(lit ast.Node, t Type) string {
	switch n := lit.(type) {
	case *ast.IntLit:
		switch t {
		case TypeByte:
			if n.Big != nil || n.Value < 0 || n.Value > 255 {
				return byteRangeMessage(intLiteralText(n))
			}
		case TypeFloat:
			if _, exact := n.Float(); !exact {
				return fmt.Sprintf("`%s` is not a Float: a Float holds every whole number up to 2^53 and only some past it, and not this one", intLiteralText(n))
			}
		}
	case *ast.FloatLit:
		if t == TypeDecimal && strings.ContainsAny(floatLiteralText(n), "eE") {
			return fmt.Sprintf("`%s` is not a Decimal: an exponent is not allowed in a Decimal", floatLiteralText(n))
		}
	}
	return ""
}

// checkNumberLiteral types node, a number literal or a negated one, as t, a
// literalNumberType, when the literal takes it (literalTakes), and reports a
// value t cannot hold. A literal t does not take keeps its own type, which
// the position then reports.
func (c *checker) checkNumberLiteral(node ast.Node, t Type) Type {
	lit := node
	u, signed := node.(*ast.Unary)
	if signed {
		lit = ungroupExpr(u.Right)
	}
	if !literalTakes(lit, t) {
		return c.checkNode(node)
	}
	c.fa.recordExprType(lit, t)
	if signed && u.Right != lit {
		c.fa.recordExprType(u.Right, t)
	}
	switch {
	case signed && t == TypeByte:
		// A Byte has no negative values, so the literal under the minus
		// is an error whatever it is.
		if n := lit.(*ast.IntLit); n.Big == nil && n.Value == 0 {
			c.addError(u.Line, u.Col, "a Byte literal has no sign: write `0` for `-0`")
		} else {
			c.addError(u.Line, u.Col, byteRangeMessage("-"+intLiteralText(n)))
		}
	case literalMisfit(lit, t) != "":
		line, col := nodeLineCol(lit)
		c.addError(line, col, literalMisfit(lit, t))
	}
	c.registerLiteralHover(lit, t)
	return t
}

// checkNumberPattern checks a number literal pattern over a value of type
// over. Over a type the literal takes from its position (literalTakes) the
// pattern is that type's literal, recorded as the value the arm compares
// with; otherwise it is a pattern of its own type.
func (c *checker) checkNumberPattern(lit ast.Node, own, over Type) {
	t := literalNumberType(over)
	if t == nil || !literalTakes(lit, t) {
		line, col := nodeLineCol(lit)
		c.checkLiteralPattern(numberText(lit), line, col, own, over)
		return
	}
	if msg := literalMisfit(lit, t); msg != "" {
		line, col := nodeLineCol(lit)
		c.addError(line, col, msg)
	}
	c.registerLiteralHover(lit, t)
	c.fa.recordExprType(lit, t)
}

// registerLiteralHover makes a hover on a number literal name the type its
// position gave it, which the spelling does not, unless an argument's hover
// already holds the spot.
func (c *checker) registerLiteralHover(lit ast.Node, t Type) {
	line, col := nodeLineCol(lit)
	pos := Pos{Line: line, Col: col}
	if _, taken := c.fa.References[pos]; taken || line <= 0 {
		return
	}
	text := numberText(lit)
	c.fa.References[pos] = &Symbol{
		Name: text,
		Kind: SymbolLiteral,
		Pos:  pos,
		Type: t,
		Span: len(text),
	}
}

// checkLiteralOperands checks the operands of a binary operator that is not
// a comparison or a pipe when one of them is written with number literals
// alone (literalArithmetic). When only one is, the other operand is checked
// first, and a type there that literals take gives it to the literals:
// `b &&& 0x7F` is a Byte and `2 * n`, with n a Decimal, a Decimal. When both
// are, they take the type expected of the operation, if a literal takes it,
// and otherwise the type of their least flexible literal (literalForm):
// `7 / 2` where a Float is expected divides two Floats, and so does
// `7 / 2.0` with nothing expected. ok is false otherwise, and the caller
// checks the operands as it always does.
func (c *checker) checkLiteralOperands(n *ast.Binary, expected Type) (left, right Type, ok bool) {
	leftLit, rightLit := literalArithmetic(n.Left), literalArithmetic(n.Right)
	switch {
	case leftLit && rightLit:
		lt := literalExpected(n, expected)
		if lt == nil {
			lt = literalForm(n)
		}
		if lt == nil {
			return nil, nil, false
		}
		return c.checkNodeExpecting(n.Left, lt), c.checkNodeExpecting(n.Right, lt), true
	case rightLit:
		left = c.checkNode(n.Left)
		right = c.checkLiteralOperand(n.Right, left)
		return left, right, true
	case leftLit:
		right = c.checkNode(n.Right)
		left = c.checkLiteralOperand(n.Left, right)
		return left, right, true
	}
	return nil, nil, false
}

// checkLiteralOperand checks an operand that holds a number literal against
// the other operand's type when that type has one literals take in it
// (`b &&& 0x7F`, `bytes == [0x81, 0x00]`, `n * 2`), and on its own
// otherwise.
func (c *checker) checkLiteralOperand(operand ast.Node, other Type) Type {
	if literalInType(other) {
		return c.checkOperandAgainst(operand, other)
	}
	return c.checkNode(operand)
}

// checkLiteralComparison checks a comparison's operands when one of them
// holds a number literal and neither takes its type from its position
// otherwise: the right one against the left (checkLiteralOperand) when it
// holds one, as in `[b, 0x42] == [0x41, 0x42]`, else the left one against the
// right, checked first. When both are written with literals alone, they
// take the type of their least flexible literal (literalForm): `1 == 1.0`
// compares two Floats. ok is false when neither holds a literal, and when
// every literal of the two is an integer one.
func (c *checker) checkLiteralComparison(n *ast.Binary) (left, right Type, ok bool) {
	if literalArithmetic(n.Left) && literalArithmetic(n.Right) {
		lt := literalForm(n)
		if lt == nil {
			return nil, nil, false
		}
		return c.checkNodeExpecting(n.Left, lt), c.checkNodeExpecting(n.Right, lt), true
	}
	switch {
	case holdsNumberLiteral(n.Right):
		left = c.checkNode(n.Left)
		right = c.checkLiteralOperand(n.Right, left)
		return left, right, true
	case holdsNumberLiteral(n.Left):
		right = c.checkNode(n.Right)
		left = c.checkLiteralOperand(n.Left, right)
		return left, right, true
	}
	return nil, nil, false
}
