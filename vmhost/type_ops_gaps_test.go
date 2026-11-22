package vmhost

import (
	"regexp"
	"testing"
)

// typeOpGap is a failure of the type × operation grid (type_ops_test.go):
// the cells of one cause, and a minimal reproducer of it.
type typeOpGap struct {
	name string
	// kind is what the cells and the reproducer do: "declines" (the
	// builder declines), "panics", "untyped", "crash", "wrong output" (the
	// run traps or prints the wrong thing), "should reject" (the checker
	// accepts a program it should reject: the reproducer is accepted, and
	// the cells then fail however they do), or "should accept" (the checker
	// rejects a program it should accept).
	kind string
	// fix says where the fix belongs.
	fix string
	// cells matches the names of the cells the gap excuses.
	cells *regexp.Regexp
	// detail matches the outcome's detail, in the cells and the
	// reproducer: for a decline, the builder's reason.
	detail *regexp.Regexp
	// src is the reproducer: a program with a `fn main` that runs, its
	// asserts holding, once the gap is fixed; for "should reject", one the
	// checker should reject.
	src string
}

// knownTypeOpGaps are the grid's failures. A fix removes its entry in the
// same change.
var knownTypeOpGaps = []typeOpGap{
	{
		name: "an interface value as a ParseFields field",
		kind: "should reject",
		fix: "a field's Parse and Display are asked of typeImplementsInterface, which answers true for a type with no impl name " +
			"(an Iter, an existential, a conjunction), so the checker admits a record no Parse reads (analysis)",
		cells:  regexp.MustCompile(`^(iter|iter unit|iter of iters|display value|user interface value|interface conjunction value) × parse fields$`),
		detail: regexp.MustCompile(``),
		src:    "import std::parse\n\nfn main()\n    _ = parse.write_fields({v: [1] |> Iter.map(fn n -> n)})\nend\n",
	},
	{
		name: "a type parameter as a ParseFields field",
		kind: "should reject",
		fix: "a field's Parse is asked of typeImplementsInterface, which answers true for a type holding a type parameter " +
			"rather than from the parameter's bounds, so `{v: T}` with T bound only by Display is admitted (analysis)",
		cells:  regexp.MustCompile(`^type parameter × parse fields$`),
		detail: regexp.MustCompile(``),
		src:    "import std::parse\n\nfn texts<T>(x: T) -> List<(String, String)> where T: Display\n    parse.write_fields({v: x})\nend\n\nfn main()\n    _ = texts(1)\nend\n",
	},
	{
		name: "a refinement read by its parent's Parse",
		kind: "wrong output",
		fix: "a refinement has its parent's impls, so a field of one is read by the parent's `parse` and its predicate is never " +
			"checked: `Port` (`p >= 1`) reads \"0\"; read_fields checks the predicate, or the checker refuses the field (a decision for the owner)",
		cells:  regexp.MustCompile(`^(refinement|refinement of two parents|intersection of subtypes|string refinement|string refinement walked) × parse fields$`),
		detail: regexp.MustCompile(`assert`),
		src: "import\n    std::assertions.AssertionFailure\n    std::parse\nend\n\nsubtype Port Int when fn p -> p >= 1\n\n" +
			"fn main() -> Result<Unit, AssertionFailure>\n    assert parse.read_fields<{v: Port}>({\"v\" => \"0\"}) == None\n    Ok(Unit)\nend\n",
	},
}

// knownTypeOpGapFor is the gap that excuses c's outcome o, or nil.
func knownTypeOpGapFor(c toCell, o mxOutcome) *typeOpGap {
	for i := range knownTypeOpGaps {
		g := &knownTypeOpGaps[i]
		kind := g.kind
		switch kind {
		case "should reject":
			// The checker accepts it, so the builder or the run fails it
			// however it does.
			kind = o.class
		case "should accept":
			kind = "unexpected rejection"
		}
		if kind == o.class && g.cells.MatchString(c.name()) && g.detail.MatchString(o.detail) {
			return g
		}
	}
	return nil
}

// typeOpOutcome checks and runs src with no expectation of it: "rejected"
// with the checker's text, a lowering failure, a crash, "wrong output" for
// a run that traps, or "ok".
func typeOpOutcome(dir, src string) mxOutcome {
	var p *Program
	lo := checkLowersKeeping(dir, src, &p)
	if !lo.accepted {
		return mxOutcome{class: "rejected", detail: lo.rejection}
	}
	if o, done := mxCheckOutcome(lo, "", "", ""); done {
		return o
	}
	plan := mxPlan(p)
	if plan.main == nil {
		return mxOutcome{class: "crash", detail: "nothing ran: main is not retained"}
	}
	if o, done := mxRunFailure(runOnce(p, plan, dir, nil)); done {
		return o
	}
	return mxOutcome{class: "ok"}
}

// TestKnownTypeOpGaps holds each knownTypeOpGaps reproducer to its kind:
// it fails the way the gap says, with a detail the gap matches. When one
// stops failing that way, the gap is fixed: remove the entry.
func TestKnownTypeOpGaps(t *testing.T) {
	t.Setenv("NOMI_DEBUG_LOWERING", "1")
	for _, g := range knownTypeOpGaps {
		t.Run(g.name, func(t *testing.T) {
			o := typeOpOutcome(t.TempDir(), g.src)
			switch g.kind {
			case "should reject":
				if o.class == "rejected" {
					t.Fatalf("the checker rejects the reproducer of %s now; if that is the fix (%s), remove the entry:\n%s\n%s",
						g.name, g.fix, numbered(g.src), o.detail)
				}
				return
			case "should accept":
				if o.class != "rejected" || !g.detail.MatchString(o.detail) {
					t.Fatalf("the checker no longer rejects the reproducer of %s with %s; if that is the fix (%s), remove the entry:\n%s\n%s",
						g.name, g.detail, g.fix, numbered(g.src), o.detail)
				}
				return
			}
			if o.class != g.kind || !g.detail.MatchString(o.detail) {
				t.Fatalf("the reproducer of %s is %s now, not %s matching %s; if it is fixed (%s), remove the entry:\n%s\n%s",
					g.name, o.class, g.kind, g.detail, g.fix, numbered(g.src), o.detail)
			}
		})
	}
}
