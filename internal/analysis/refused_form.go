package analysis

import "github.com/nomi-language/nomi/internal/ast"

// A construction this file may not write is refused once.
//
// Building a value of an opaque type outside its file is refused wherever
// the form's check meets it: at the type's name, at a variant's name, in a
// literal's head, in the call form's own check (refuseOpaqueConstruction).
// That check then goes on, through the code every construction of the type
// takes, and what it says next is about a form that builds nothing: how
// many arguments `Meters()` takes, a field `Span{low: 1}` leaves out, the
// type the position expected instead of a Meters.
//
// So the refusal ends the form's checking. refuseForm notes the form being
// checked when the refusal is reported, and endRefused, which checkNode and
// checkNodeExpecting run as they leave every expression, drops what the
// form's check reported after it and gives the form no type, as any
// expression with an error of its own has none. The form's operands are
// expressions of their own: each is still checked, and an error one of
// them reports is kept (`Meters(nope)` is the refusal and the unbound
// name). A constructor's name refused as a function value, `Iter.map(ns,
// Len.Meters)`, keeps the function type it has, which builds nothing and
// lets the call it is passed to be solved.

// refusedForm is one refused construction whose form is still being
// checked.
type refusedForm struct {
	// form is the construction: a call, a literal, a pipe, or a name.
	form ast.Node
	// at is the index of the refusal in c.errors, and line and col where
	// it stands, by which it is known to be there still: a check whose
	// errors are dropped (headNames) may have reported it.
	at, line, col int
	// operands are the ranges of c.errors that the form's operands
	// reported after the refusal.
	operands [][2]int
}

// refuseForm reports e, the refusal of the construction being checked, and
// notes that form so that endRefused ends its checking there. A form
// refused already is not refused twice.
func (c *checker) refuseForm(e TypeError) {
	form := c.constructionChecked()
	if n := len(c.refusals); n > 0 && form != nil && c.refusals[n-1].form == form {
		if c.refusalStands(c.refusals[n-1]) {
			return
		}
		c.refusals = c.refusals[:n-1]
	}
	c.report(e)
	if form != nil {
		c.refusals = append(c.refusals, refusedForm{form: form, at: len(c.errors) - 1, line: e.Line, col: e.Col})
	}
}

// constructionChecked is the construction the checker is inside
// (exprStack): the innermost expression, or the call or pipe stage that
// expression names the callee of, since a callee is checked as an
// expression of its own and what it names is what the call builds. Nil
// outside every expression, where a refusal ends no form's check (a call
// refused once its impl is chosen, refuseProvidedConversionCalls).
func (c *checker) constructionChecked() ast.Node {
	i := len(c.exprStack) - 1
	if i < 0 {
		return nil
	}
	top := c.exprStack[i]
	// An expression checked with a type expected and then without is on
	// the stack twice.
	for i > 0 && c.exprStack[i-1] == top {
		i--
	}
	if i == 0 {
		return top
	}
	switch parent := c.exprStack[i-1].(type) {
	case *ast.Call:
		if parent.Func == top {
			return parent
		}
	case *ast.Binary:
		if stage, ok := parent.Right.(*ast.Call); ok && parent.Op == "|>" && stage.Func == top {
			return parent
		}
	}
	return top
}

// refusalStands reports whether r's refusal is still among the errors.
func (c *checker) refusalStands(r refusedForm) bool {
	if r.at >= len(c.errors) {
		return false
	}
	e := c.errors[r.at]
	return e.Code == OpaqueConstructionCode && e.Line == r.line && e.Col == r.col
}

// endRefused answers the type of node, which the checker gave ty and whose
// check began with mark errors reported. A node that is a refused
// construction (refuseForm) has no type, unless it is a function's, and of
// what its check reported after the refusal only its operands' errors are
// kept. A node checked
// under a refused construction, after the refusal, is one of that form's
// operands, and what it reported is noted as its own.
func (c *checker) endRefused(node ast.Node, mark int, ty Type) Type {
	if len(c.refusals) == 0 {
		return ty
	}
	for i := len(c.refusals) - 1; i >= 0; i-- {
		r := c.refusals[i]
		if r.form != node {
			continue
		}
		c.refusals = c.refusals[:i]
		if c.refusalStands(r) {
			kept := c.errors[:r.at+1]
			for at := r.at + 1; at < len(c.errors); at++ {
				for _, op := range r.operands {
					if at >= op[0] && at < op[1] {
						kept = append(kept, c.errors[at])
						break
					}
				}
			}
			c.errors = kept
			if _, function := resolveTypeVar(ty).(*FuncType); !function {
				ty = nil
			}
		}
		break
	}
	if n := len(c.refusals); n > 0 && len(c.errors) > mark {
		r := &c.refusals[n-1]
		if mark > r.at && c.checkedUnder(node, r.form) {
			r.operands = append(r.operands, [2]int{mark, len(c.errors)})
		}
	}
	return ty
}

// checkedUnder reports whether node, the innermost expression being
// checked, stands directly under form among the expressions the checker
// is inside (exprStack).
func (c *checker) checkedUnder(node, form ast.Node) bool {
	i := len(c.exprStack) - 1
	for i >= 0 && c.exprStack[i] == node {
		i--
	}
	return i >= 0 && c.exprStack[i] == form
}
