package irbuild

import (
	"testing"
)

// THE OWNER NAME IS RESERVED, which is what lets a call on `Vector` skip the
// local-declaration guard calls on `List` and `Set` also skip.
//
// Asserted where it holds rather than fenced inside the builder: if the front
// end ever stops reserving `Vector`, a program declaring `struct Vector` would
// have `g.types["Vector"]` populated and the builder would silently redirect
// its methods to `rt.Vector`. This fails NAMING that arm instead.
func TestVector_TheOwnerNameIsReserved(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	path := stagedProgram(t, "main.nomi", map[string]string{
		"main.nomi": "import std::io\n\n" +
			"struct Vector\n  n: Int\nend\n\n" +
			"fn main()\n  v = Vector{n: 1}\n  io.print(\"${v.n}\")\nend\n",
	})
	if _, err := Analyze(path); err == nil {
		t.Fatal("the front end ACCEPTED a user `struct Vector`. vectorCall has no " +
			"local-declaration guard because `g.types[\"Vector\"]` could never be " +
			"populated; it needs one now, or a user's own Vector has its methods " +
			"redirected to rt.Vector")
	}
}

// stdGenHostSpecs holds rows of more than one module (`std/vectors`'s Vector
// beside `std/tasks`' Task and `std/type`'s Type), so a guard over the table
// must resolve each row in the module its own `origin` names.
// TestStdGenHostSpecsMatchStdSource does; this pins the property that makes
// that widening reachable, since it passes on a one-module table too.
func TestVector_SpecTableIsNoLongerOneModule(t *testing.T) {
	origins := map[string]int{}
	for i := range stdGenHostSpecs {
		origins[stdGenHostSpecs[i].origin]++
	}
	if len(origins) < 2 {
		t.Fatalf("stdGenHostSpecs covers %d module(s) (%v). This test exists because a "+
			"guard over that table hard-coded ONE module; with the table back to one "+
			"module that guard's bug is unreachable and the widening in "+
			"TestStdGenHostSpecsMatchStdSource is unexercised — say which row was removed "+
			"and whether the widening should stay", len(origins), origins)
	}
	if origins["std/vectors"] != 1 {
		t.Fatalf("stdGenHostSpecs has %d std/vectors row(s), want exactly 1: %v",
			origins["std/vectors"], origins)
	}
}
