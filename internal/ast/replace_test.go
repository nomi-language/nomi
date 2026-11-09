package ast

import "testing"

// Replace swaps a node in an interface field, a slice element and a field
// of a struct held by value in a slice.
func TestReplaceSwapsEverySlotThatCanHoldTheReplacement(t *testing.T) {
	inField, inSlice, inBranch := &Todo{Line: 1}, &Todo{Line: 2}, &Todo{Line: 3}
	call := &Call{Func: inField, Args: []Node{inSlice}}
	cs := &Case{Value: call, Branches: []CaseBranch{{Body: inBranch}}}
	with := map[Node]Node{
		inField:  &Ident{Name: "todo", Line: 1},
		inSlice:  &Ident{Name: "todo", Line: 2},
		inBranch: &Ident{Name: "todo", Line: 3},
	}
	Replace([]Node{cs}, with)
	for i, got := range []Node{call.Func, call.Args[0], cs.Branches[0].Body} {
		if id, ok := got.(*Ident); !ok || id.Line != i+1 {
			t.Errorf("slot %d holds %#v, want the identifier on line %d", i, got, i+1)
		}
	}
}
