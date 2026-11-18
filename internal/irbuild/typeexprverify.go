package irbuild

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// recordedTypeExpr is the type the checker recorded for te, a type
// expression of the source being lowered (analysis.FileAnalysis.TypeExprTypes
// of srcFA), or the type of one in code the builder wrote for a block-local
// declaration (synthTypeExprs). ok is false when neither holds te; t is nil
// when the checker recorded that te names no type.
func (g *gen) recordedTypeExpr(te ast.TypeExpr) (t analysis.Type, ok bool) {
	if fa := g.srcFA(); fa != nil {
		if t, ok = fa.TypeExprTypes[te]; ok {
			return t, true
		}
	}
	t, ok = g.synthTypeExprs[te]
	return t, ok
}

// verifyTypeOf panics, in a test binary or under NOMI_SUBST_VERIFY, when
// k, the kind typeOf works out for te, is not the kind of the type the
// checker recorded for te (recordedTypeExpr, project). typeOf calls it for
// its outermost call, with typeOfDepth still counting that call, so a
// type expression projecting resolves is not checked in turn.
func (g *gen) verifyTypeOf(te ast.TypeExpr, k kind) {
	rec, ok := g.recordedTypeExpr(te)
	if !ok {
		g.typeOfFailure(te, k, "the checker recorded no type for it")
		return
	}
	// kindInvalid: mechanical — a record that names no type agrees only with a refusal.
	if rec == nil && k == kindInvalid {
		return
	}
	if pk := g.project(rec); !g.substKindsAgree(pk, k) {
		g.typeOfFailure(te, k, fmt.Sprintf("the checker's type for it, %s (%T), is the kind %s", rec, rec, pk.nomi()))
	}
}

func (g *gen) typeOfFailure(te ast.TypeExpr, k kind, why string) {
	panic(fmt.Sprintf("irbuild: typeOf gives `%s` at %s:%d (%T) the kind %s, and %s",
		te.TypeString(), g.nomiPath, te.LineNum(), te, k.nomi(), why))
}
