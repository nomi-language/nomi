package analysis

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
)

// The stdlib's own `impl` errors are ones std.Load records, as a program's
// build reports them in its own files: two `impl Iface` blocks for one
// interface in one file, and an `impl T` of a type. A build over the
// stdlib's base folds only the program's files, so before
// StdImplBlockErrors no build saw two std blocks together: a program
// reaching the module was refused at lowering instead, with no error.
func TestStdImplBlockErrors_TwoBlocksForOneTypeInOneFile(t *testing.T) {
	const twice = "pub interface Shape\n    fn area(s: self) -> Int\nend\n\nimpl Shape\n    pub fn a(_n: Int) -> Int\n        1\n    end\nend\n\nimpl Shape\n    pub fn b(_n: Int) -> Int\n        2\n    end\nend\n"
	fa, nodes := checkNodes(t, twice)
	fa.FilePath = "std/thing.nomi"
	errs := StdImplBlockErrors(map[string]*FileAnalysis{"thing": fa}, map[string][]ast.Node{"thing": nodes})
	if len(errs["thing"]) != 1 || !strings.Contains(errs["thing"][0].Message, "duplicate type-owned impl: `impl Shape` appears 2 times") {
		t.Fatalf("errors = %v, want one duplicate type-owned impl error for std/thing", errs)
	}

	const ofType = "pub struct P\n    x: Int\n\n    pub fn a(p: P) -> Int\n        p.x\n    end\nend\n\nimpl P\n    pub fn b(p: P) -> Int\n        p.x\n    end\nend\n"
	fa, nodes = checkNodes(t, ofType)
	fa.FilePath = "std/thing.nomi"
	errs = StdImplBlockErrors(map[string]*FileAnalysis{"thing": fa}, map[string][]ast.Node{"thing": nodes})
	if len(errs["thing"]) != 1 || errs["thing"][0].Code != ImplOfTypeCode {
		t.Fatalf("errors = %v, want one %s error for std/thing", errs, ImplOfTypeCode)
	}

	const once = "pub struct P\n    x: Int\n\n    pub fn a(p: P) -> Int\n        p.x\n    end\nend\n"
	fa, nodes = checkNodes(t, once)
	fa.FilePath = "std/thing.nomi"
	if errs := StdImplBlockErrors(map[string]*FileAnalysis{"thing": fa}, map[string][]ast.Node{"thing": nodes}); len(errs) != 0 {
		t.Fatalf("a type's body reported %v", errs)
	}
}
