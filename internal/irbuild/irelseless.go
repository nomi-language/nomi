package irbuild

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// irElseless is the region of an `if` with no `else`, or an `else if`
// chain with no final `else`, that the checker typed `Maybe<T>`
// (analysis.FileAnalysis.ElselessIfs): each arm's value is the Maybe
// itself, and the missing `else` writes `None`.
type irElseless struct {
	head  *ast.If
	maybe kind
	none  *variantDef
	// links are the chain's `if`s, head included: the else arm that is one
	// continues the region, and any other nested `if` is a value of its own.
	links map[*ast.If]bool
}

// elselessType is the Maybe type the checker gave t, an `if` with no
// `else` whose branches are a Maybe, or nil. A pipe's `if` stage is
// lowered from a copy of its node (irpipe.go), which splicedIfs maps back.
func (g *gen) elselessType(t *ast.If) analysis.Type {
	if orig, ok := g.splicedIfs[t]; ok {
		t = orig
	}
	fa := g.srcFA()
	if fa == nil {
		return nil
	}
	return fa.ElselessIfs[t]
}

// How ifRegion lowers an `if`, as enterElseless decides.
const (
	// elselessNo: t is no elseless region's head, or sig already lowers it.
	elselessNo = iota
	// elselessArms: each arm writes its Maybe, with the signature answered.
	elselessArms
	// elselessValue: the region's result is not a Maybe (an interface
	// the Maybe enters, `ToHtml` in an `Html` literal's slot), so t is
	// lowered as a Maybe value and that value enters the result.
	elselessValue
)

// enterElseless is how ifRegion lowers t under sig, and for elselessArms
// the signature t's arms are lowered with.
func (bl *irScalarBuilder) enterElseless(t *ast.If, sig irFuncSig) (irFuncSig, int) {
	if (sig.elseless != nil && sig.elseless.head == t) || sig.testArms {
		// A test body's statement `if` discards its value, so its arms
		// are test statements whatever their type.
		return sig, elselessNo
	}
	ty := bl.g.elselessType(t)
	if ty == nil {
		return sig, elselessNo
	}
	maybe := sig.result
	if sig.inferResult {
		// The checker closes every type it records (analysis package doc,
		// "Elaboration"), so the Maybe is closed here.
		maybe = bl.g.project(ty)
	} else if !irMaybeKind(maybe) {
		return sig, elselessValue
	}
	if !irMaybeKind(maybe) || len(maybe.def.preludeArgs) != 1 {
		// The checker types an `if` without `else` that is no statement as
		// a Maybe (elselessType), and closes it; a declared result that is
		// not a Maybe took the elselessValue route above.
		panic("enterElseless: the checker's Maybe for an `if` without `else` projects to " + maybe.nomi())
	}
	// The prelude's Maybe, whose None the missing `else` writes.
	es := &irElseless{head: t, maybe: maybe, none: maybe.def.variant("None"), links: map[*ast.If]bool{}}
	for l := t; l != nil; {
		es.links[l] = true
		next, isIf := l.Else.(*ast.If)
		if !isIf {
			break
		}
		l = next
	}
	sig.inferResult, sig.result, sig.elseless = false, maybe, es
	return sig, elselessArms
}

// elselessAsValue lowers t, an `if` without `else` whose region's result
// is an interface its Maybe enters, as a Maybe value of its own, which
// then enters the result as any value entering it does.
func (bl *irScalarBuilder) elselessAsValue(t *ast.If, sig irFuncSig) (kind, bool) {
	val, k, _, ok := bl.inferredRegionValue(t, false)
	if !ok {
		return kindInvalid, false
	}
	have := k
	if val, k, ok = bl.coerceEmpty(t, val, k, sig.result); !ok {
		return kindInvalid, false
	}
	if k != sig.result {
		// The checker accepted the Maybe entering the result, an interface
		// it implements; coerceEmpty boxes it as that interface's value.
		panic("elselessAsValue: an `if` without `else` of " + have.nomi() + " entered " + sig.result.nomi() + " as " + k.nomi())
	}
	bl.resultCopy(t, val)
	return k, true
}

// elselessNone writes `None` to the region's result from els, the edge of
// an `if` with no `else` that no branch took, and jumps to exit.
func (bl *irScalarBuilder) elselessNone(els, exit *ir.Block, t *ast.If, es *irElseless) kind {
	prev := bl.b
	bl.b = els
	v, k, _, _ := bl.variantValue(t, es.maybe.def, es.none, nil, true)
	bl.resultCopy(t, v)
	bl.b.SetTerm(ir.NewJump(bl.g.irNodePos(t), exit.ID()))
	bl.b = prev
	return k
}

// elselessArmRegion reports whether an elseless region's arm that is the
// region nested lowers into the region's result directly, as a link of its
// chain does. Any other `if` or `case` is lowered as the arm's Maybe value.
func elselessArmRegion(nested ast.Node, es *irElseless) bool {
	t, isIf := nested.(*ast.If)
	return isIf && es.links[t]
}

// unitElselessSig is sig for t when t heads an `if` without `else` the
// checker did not type a Maybe, which is Unit (analysis package doc, "If
// without else"): its arms are lowered against Unit, so an arm ending in
// an `assert` or a `dbg` drops its value as a Unit branch has none. Any
// other `if`, and one a test body's arms or a Maybe region lower, keeps
// sig.
func unitElselessSig(t *ast.If, sig irFuncSig) irFuncSig {
	if sig.testArms || sig.elseless != nil || !(sig.inferResult || sig.result == kindUnit) {
		return sig
	}
	for l := t; ; {
		switch e := l.Else.(type) {
		case nil:
			sig.inferResult, sig.result, sig.elselessUnit = false, kindUnit, true
			return sig
		case *ast.If:
			l = e
		default:
			return sig
		}
	}
}

// droppedStatement reports whether body, an arm's value, is a statement
// whose value a block drops: an `assert` or `refute`, or a `dbg`.
func droppedStatement(body ast.Node) bool {
	switch b := body.(type) {
	case *ast.Assertion:
		return !b.Check
	case *ast.Dbg:
		return true
	}
	return false
}
