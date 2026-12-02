package irbuild

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
)

// literalType is the number type the checker recorded for the number
// literal lit where its position gave it one (internal/analysis's
// number_literal.go): Byte, Float or Decimal, a subtype's literal at its
// base. Nil where the literal is its own type.
func (g *gen) literalType(lit ast.Node) analysis.Type {
	if g.fa == nil {
		return nil
	}
	ty := g.srcFA().ExprTypes[lit]
	if ty == nil {
		return nil
	}
	return analysis.LiteralTakesType(lit, analysis.ResolveClosed(ty))
}

// numberLiteral lowers a number literal at the type the checker recorded for
// it (literalType), or at its own: an integer literal is an Int, a Byte, a
// Float or a Decimal, a float literal a Float or a Decimal, a percent literal
// a Decimal or a Float, and a decimal literal a Decimal. A Decimal is built
// from the literal's text, so its text sets its scale: `1.50` is 1.50, as
// `1.50d` is, and `250%` is 2.50 (ast.PercentLit's Decimal). A percent
// literal's Float is the one nearest its exact value. The checker refuses a
// literal its type does not hold (a Byte past 255, a Decimal with an
// exponent), so none reaches here; a Decimal's text that does not parse
// declines (decimalConst).
func (bl *irScalarBuilder) numberLiteral(lit ast.Node) (ir.Temp, kind, bool, bool) {
	pos := bl.g.irNodePos(lit)
	t := bl.g.literalType(lit)
	switch n := lit.(type) {
	case *ast.IntLit:
		switch t {
		case analysis.TypeByte:
			if n.Big != nil || n.Value < 0 || n.Value > 255 {
				panic("irbuild: numberLiteral: the checker gave a Byte to an integer literal outside 0 to 255, which checkNumberLiteral refuses")
			}
			c := ir.NewByte(pos, bl.f.NewTemp(), uint8(n.Value))
			bl.b.Append(c)
			return c.Dst(), irByteKind(), true, true
		case analysis.TypeFloat:
			f, _ := n.Float()
			return bl.floatConst(pos, f)
		case analysis.TypeDecimal:
			return bl.decimalConst(pos, n.Decimal())
		}
		c := ir.NewInt(pos, bl.f.NewTemp(), n.Value)
		if n.Big != nil {
			c = ir.NewBigInt(pos, c.Dst(), n.Big)
		}
		bl.b.Append(c)
		return c.Dst(), kindInt, true, true
	case *ast.FloatLit:
		if t == analysis.TypeDecimal {
			return bl.decimalConst(pos, n.Lexeme)
		}
		return bl.floatConst(pos, n.Value)
	case *ast.PercentLit:
		if t == analysis.TypeFloat {
			return bl.floatConst(pos, n.Float())
		}
		return bl.decimalConst(pos, n.Decimal())
	case *ast.DecimalLit:
		return bl.decimalConst(pos, n.Lexeme)
	}
	panic("irbuild: numberLiteral: lit is an IntLit, a FloatLit, a PercentLit or a DecimalLit")
}

func (bl *irScalarBuilder) floatConst(pos ir.Pos, f float64) (ir.Temp, kind, bool, bool) {
	c := ir.NewFloat(pos, bl.f.NewTemp(), f)
	bl.b.Append(c)
	return c.Dst(), kindFloat, true, true
}

// decimalConst is a Decimal constant of text, a number with an optional `d`
// after it, or a decline where text is no Decimal.
func (bl *irScalarBuilder) decimalConst(pos ir.Pos, text string) (ir.Temp, kind, bool, bool) {
	if _, err := rt.ParseDecimalLexeme(text); err != nil {
		return ir.NoTemp, kindInvalid, false, false
	}
	c := ir.NewDecimal(pos, bl.f.NewTemp(), text)
	bl.b.Append(c)
	return c.Dst(), decimalKind(), true, true
}
