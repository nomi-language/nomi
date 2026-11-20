package irbuild

import (
	"fmt"
	"sort"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/std"
)

// The classes of std signature position where the kind a std function's
// written type has by name (stdTypeKind, through its module's anchors) and
// the projection of the checker's type for it (projectShared) differ, and
// the most positions each may hold. Each maximum only goes down: a position
// that starts agreeing lowers the number, and a difference in no class fails.
//
// In every class the by-name resolver refuses and the projection answers,
// so the function is refused as a shared std function today ("outside the
// scalar subset") or takes the program-std route (stdProgSigWhy).
var maxSigKindDifferences = map[string]int{
	// A module-qualified spelling (`io.Error`, `host.Records`,
	// `Result<Unit, io.Error>`): the anchors are keyed by bare name, and a
	// qualified name misses them.
	"qualified": 35,
	// A refinement's base (`base(Codepoint)`, in the generated `try_from`
	// and `unchecked`), which is the base of a subtype written as itself.
	"refinement base": 2,
	// An anonymous record (`{content_type: String, body: Bytes}`), which no
	// anchor family covers.
	"anonymous record": 1,
	// A std type that no anchor family holds: a nil-inner marker
	// (`ChannelClosed`, `TimedOut`) and a named prelude payload (`Failure`).
	"unanchored std type": 4,
}

// TestStdSignatureKindsMatchTheProjection compares, at every parameter and
// result of every std function the index files, the kind the by-name
// resolver gives the written type with the projection of the type the
// checker recorded for it. Equal positions are counted; each differing one
// must fall in a class of maxSigKindDifferences, within its maximum. -v lists
// the differing positions with each function's lowering today.
func TestStdSignatureKindsMatchTheProjection(t *testing.T) {
	lib := std.Load()
	modules := make([]string, 0, len(lib.Nodes))
	for name := range lib.Nodes {
		modules = append(modules, name)
	}
	sort.Strings(modules)
	equal, unrecorded := 0, 0
	byClass := map[string][]string{}
	for _, module := range modules {
		fa := lib.Files[module]
		for _, c := range collectStdCandidates(module, lib.Nodes[module], stdAnchorsOf(fa)) {
			f := c.f
			params, ret := stdSigOf(f.node)
			check := func(where string, te ast.TypeExpr, byName kind) {
				rec, recorded := fa.TypeExprTypes[te]
				if !recorded {
					unrecorded++
					return
				}
				projected := projectShared(rec)
				if projected == byName {
					equal++
					return
				}
				class := sigKindDifferenceClass(te, byName, projected)
				why := f.why
				if why == "" {
					why = "lowered as a shared std function"
				}
				byClass[class] = append(byClass[class], fmt.Sprintf("%s %s `%s`: by name %s, projected %s; today: %s",
					f.key, where, typeText(te), sigKindName(byName), sigKindName(projected), why))
			}
			for i, p := range params {
				if p.TypeAnnotation != nil {
					check(fmt.Sprintf("param %d %s", i, p.Name), p.TypeAnnotation, f.params[i])
				}
			}
			if ret != nil {
				check("result", ret, f.result)
			}
		}
	}
	classes := make([]string, 0, len(byClass))
	for class := range byClass {
		classes = append(classes, class)
	}
	sort.Strings(classes)
	differ := 0
	for _, class := range classes {
		sites := byClass[class]
		differ += len(sites)
		t.Logf("%s: %d\n  %s", class, len(sites), strings.Join(sites, "\n  "))
		max, listed := maxSigKindDifferences[class]
		switch {
		case !listed:
			t.Errorf("%d positions differ in no listed class (%s); see the log", len(sites), class)
		case len(sites) > max:
			t.Errorf("%s: %d positions, the maximum is %d", class, len(sites), max)
		case len(sites) < max:
			t.Errorf("%s: %d positions, below the maximum %d; lower it", class, len(sites), max)
		}
	}
	for class, max := range maxSigKindDifferences {
		if _, seen := byClass[class]; !seen && max > 0 {
			t.Errorf("%s: no positions, the maximum is %d; delete the class", class, max)
		}
	}
	t.Logf("%d positions equal, %d differ, %d with no recorded type", equal, differ, unrecorded)
	if equal == 0 {
		t.Fatal("no position compared, so the classes above say nothing")
	}
}

// sigKindDifferenceClass names why the two answers for te differ, or says
// that it is no listed class.
func sigKindDifferenceClass(te ast.TypeExpr, byName, projected kind) string {
	if byName != kindInvalid || projected == kindInvalid {
		return fmt.Sprintf("unlisted: by name %s, projected %s", sigKindName(byName), sigKindName(projected))
	}
	var qualified, anon bool
	ast.Inspect(te, func(n ast.Node) bool {
		switch n.(type) {
		case *ast.QualifiedType:
			qualified = true
		case *ast.AnonStructType:
			anon = true
		}
		return true
	})
	switch {
	case qualified:
		return "qualified"
	case anon:
		return "anonymous record"
	}
	if _, isBase := te.(*ast.RefinementBaseType); isBase {
		return "refinement base"
	}
	return "unanchored std type"
}

func sigKindName(k kind) string {
	if k == kindInvalid {
		return "<none>"
	}
	return k.nomi()
}

// stdSigOf is a std function declaration's parameters and written result.
func stdSigOf(n ast.Node) ([]ast.Param, ast.TypeExpr) {
	switch d := n.(type) {
	case *ast.FuncDef:
		return d.Params, d.ReturnTypeExpr
	case *ast.ExternFunc:
		return d.Params, d.ReturnTypeExpr
	case *ast.InterfaceMethod:
		return d.Params, d.ReturnTypeExpr
	}
	return nil, nil
}
