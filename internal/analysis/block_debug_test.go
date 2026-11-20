package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// The universal Debug of a type a body declares is resolved and checked in
// the declaring block (FileBodies.BlockDebug), so every identifier in it
// has a reference, a read of its parameter or of a payload binder names a
// declaration in the impl's own body, and VerifyElaboration finds every
// record it holds a module-level type's synthesized Debug to. A variant
// the block declares named like the protocol (`Debug`) does not take the
// name the synthesized body calls through.
func TestBlockDebug_IsCheckedInItsBlock(t *testing.T) {
	fa, nodes, errs := checkSourceNodesWithStdlib(`fn show() -> Bool
    enum Shape
        Dot
        Debug
        Circle(Int)
        Boxed(Inner)
    end

    struct Inner
        n: Int
    end

    type Id Int

    Shape.Boxed(Inner{n: 2}) == Shape.Dot and Id(3) == Id(3)
end
`)
	expectNoStdlibErrors(t, errs)
	if len(fa.BlockDebug) != 3 {
		t.Fatalf("the body declares 3 types and %d have a universal Debug", len(fa.BlockDebug))
	}
	idents := 0
	for decl, impl := range fa.BlockDebug {
		if !analysis.IsSynthesizedLine(impl.Line) {
			t.Errorf("the Debug of %v is at line %d, outside the synthesized band", decl, impl.Line)
		}
		ast.Inspect(impl, func(n ast.Node) bool {
			id, ok := n.(*ast.Ident)
			if !ok {
				return true
			}
			idents++
			sym := fa.References[analysis.Pos{Line: id.Line, Col: id.Col}]
			if sym == nil {
				t.Errorf("`%s` at %d:%d in the Debug of a block-local type has no reference", id.Name, id.Line, id.Col)
				return true
			}
			if (sym.Kind == analysis.SymbolParam || sym.Kind == analysis.SymbolBinding) && !analysis.IsSynthesizedLine(sym.Pos.Line) {
				t.Errorf("`%s` in the Debug of a block-local type resolves to %d:%d, outside its body", id.Name, sym.Pos.Line, sym.Pos.Col)
			}
			return true
		})
	}
	if idents == 0 {
		t.Fatal("the synthesized bodies name nothing")
	}
	for _, v := range analysis.VerifyElaboration(fa, nodes) {
		t.Errorf("%s", v)
	}
}
