package main

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/std"
	"github.com/nomi-language/nomi/vmhost"
)

// The public std functions the effects walk has no answer for, written and
// derived (Program.StdEffects): no lowering of their module's tests holds
// their body, so the reference gives them no "Has effects" line whether or
// not they have one, and they read as pure. A written one is a generic
// function the module's tests and examples never instantiate
// (`Actor.start`, which has an effect), or one whose calls the builder
// lowers to something other than its body (`Set.insert` is a machine
// operation, `Iter.map` builds the pipeline itself), which is pure but for
// what its callbacks do. A derived one is the derived body of a generic
// type no test instantiates. Each count only goes down.
const (
	maxUnansweredWritten = 100
	maxUnansweredDerived = 22
)

// Every public std function the reference documents is answered by the
// walk the reference's "Has effects" lines come from, but for the ones the
// two counts above hold, so a new function the walk cannot see, a generic
// one no example instantiates above all, fails here rather than reading as
// pure.
func TestReferenceEffectsAnswerEveryFunction(t *testing.T) {
	lib := std.Load()
	var written, derived []string
	for _, name := range referenceCandidates(lib) {
		entries := sortedAPIEntries(lib.Files[name], lib.Nodes[name])
		if len(entries) == 0 {
			continue
		}
		program := stdProgramOf(name)
		program.load()
		for _, e := range entries {
			s := e.Sym
			if s.Kind != analysis.SymbolFunction || program.answered[vmhost.DeclAt{Line: s.Pos.Line, Col: s.Pos.Col}] {
				continue
			}
			qualified := s.Name
			if s.OwningType != "" {
				qualified = s.OwningType + "." + s.Name
			}
			if analysis.IsSynthesizedLine(s.Pos.Line) {
				derived = append(derived, fmt.Sprintf("std::%s %s (derived)", stdImportPath(name), qualified))
			} else {
				written = append(written, fmt.Sprintf("std::%s %s at line %d", stdImportPath(name), qualified, s.Pos.Line))
			}
		}
	}
	t.Logf("%d written and %d derived public std functions the walk has no answer for", len(written), len(derived))
	for _, c := range []struct {
		what  string
		found []string
		max   int
		fix   string
	}{
		{"written", written, maxUnansweredWritten, "give the function a `//!` example that calls it, so its module's tests lower the body the walk reads"},
		{"derived", derived, maxUnansweredDerived, "a test of the module that uses the derived body at some type lowers it"},
	} {
		switch {
		case len(c.found) > c.max:
			t.Errorf("%d %s public std functions have no effects answer, over %d; %s. They are:\n  %s",
				len(c.found), c.what, c.max, c.fix, strings.Join(c.found, "\n  "))
		case len(c.found) < c.max:
			t.Errorf("%d %s public std functions have no effects answer, under %d: lower the count to %d", len(c.found), c.what, c.max, len(c.found))
		}
	}
}
