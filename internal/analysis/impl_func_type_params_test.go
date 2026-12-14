package analysis

import (
	"maps"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
)

const implFuncTypeParamsSrc = `interface Pairs
    fn pair<A, B>(p: self, a: A, b: B) -> (A, B)
    fn count(p: self) -> Int
end

struct Same
    n: Int
end

impl Pairs for Same
    fn pair<A, B>(_p: Same, a: A, b: B) -> (A, B)
        (a, b)
    end

    fn count(p: Same) -> Int
        p.n
    end
end

struct Swapped
    n: Int
end

impl Pairs for Swapped
    fn pair<Y, X>(_p: Swapped, a: X, b: Y) -> (X, Y)
        (a, b)
    end

    fn count(p: Swapped) -> Int
        p.n
    end
end
`

// TestImplFuncTypeParams_MatchedBySignature: the checker records which of
// an impl function's own type parameters stands for each of the interface
// function's, matched by the signatures, so a renamed and reordered list
// (`fn pair<Y, X>` with `a: X`) maps A to X and B to Y. A function the
// interface declares with no type parameter of its own has no record, and
// the verifier finds nothing missing.
func TestImplFuncTypeParams_MatchedBySignature(t *testing.T) {
	fa, nodes := checkNodes(t, implFuncTypeParamsSrc)
	got := map[string]map[string]string{}
	for _, n := range nodes {
		ib, ok := n.(*ast.ImplBlock)
		if !ok {
			continue
		}
		for _, item := range ib.Items {
			fd, ok := item.(*ast.FuncDef)
			if !ok {
				continue
			}
			names, recorded := fa.ImplFuncTypeParams[fd]
			if fd.Name == "count" {
				if recorded {
					t.Errorf("%s's count: want no record, got %v", TypeExprBaseName(ib.Receiver), names)
				}
				continue
			}
			got[TypeExprBaseName(ib.Receiver)] = names
		}
	}
	want := map[string]map[string]string{
		"Same":    {"A": "A", "B": "B"},
		"Swapped": {"A": "X", "B": "Y"},
	}
	for recv, w := range want {
		if !maps.Equal(got[recv], w) {
			t.Errorf("%s's pair: want %v, got %v", recv, w, got[recv])
		}
	}
	for _, v := range VerifyElaboration(fa, nodes) {
		if v.Category == ElabImplFuncTypeParamsUnrecorded {
			t.Errorf("the verifier reports %s", v)
		}
	}
}
