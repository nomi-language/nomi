package irbuild

import (
	"fmt"
	"sort"
	"strings"
	"sync"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// typeExprCensus counts, while a test has it open, how the kind typeOf
// works out for a type expression compares with the kind of the type the
// checker recorded for it (analysis.FileAnalysis.TypeExprTypes), projected
// at this instance: each type expression of one program's lowering once
// per kind. It decides nothing; it measures whether typeOf could be the
// kind of the recorded type. Only a program's lowering is counted, as
// substCensus counts.
var typeExprCensus struct {
	sync.Mutex
	open     bool
	lowered  *stdInstances
	seen     map[string]bool
	causes   map[string]int
	examples map[string][]string
}

// noteTypeOf counts te, whose kind typeOf worked out as k, in the census
// when one is open.
func (g *gen) noteTypeOf(te ast.TypeExpr, k kind) {
	if g.stdInsts == nil || g.notingTypeOf {
		return
	}
	c := &typeExprCensus
	c.Lock()
	open := c.open
	c.Unlock()
	if !open {
		return
	}
	// Projecting the recorded type may resolve type expressions itself.
	g.notingTypeOf = true
	cause := g.typeOfAgreement(te, k)
	g.notingTypeOf = false
	c.Lock()
	defer c.Unlock()
	if !c.open {
		return
	}
	if c.lowered != g.stdInsts {
		c.lowered, c.seen = g.stdInsts, map[string]bool{}
	}
	key := fmt.Sprintf("%p\x00%s", te, k.nomi())
	if c.seen[key] {
		return
	}
	c.seen[key] = true
	c.causes[cause]++
	if cause != "agree" && len(c.examples[cause]) < 3 {
		line := te.LineNum()
		c.examples[cause] = append(c.examples[cause], fmt.Sprintf("line %d `%s` builder %s", line, te.TypeString(), k.nomi()))
	}
}

// typeOfAgreement names how k, typeOf's kind for te, compares with the
// recorded type's kind.
func (g *gen) typeOfAgreement(te ast.TypeExpr, k kind) string {
	if g.fa == nil {
		return "no analysis"
	}
	rec, ok := g.fa.TypeExprTypes[te]
	switch {
	case !ok:
		return "no record in this gen's file"
	case rec == nil:
		return "recorded as naming no type"
	}
	t := g.checkerTypeArg(rec)
	if t == nil {
		return "names a type parameter with no checker type here"
	}
	in := g
	if g.stdProgCaller != nil {
		in = g.stdProgCaller
	}
	pk := in.project(t)
	switch {
	case in.substKindsAgree(pk, k):
		return "agree"
	// kindInvalid: mechanical — the census names the side that has no kind; it reports nothing.
	case k == kindInvalid:
		return fmt.Sprintf("builder declines, checker %T", analysis.ResolveTypeVar(t))
	// kindInvalid: mechanical — as above, for the checker's side.
	case pk == kindInvalid:
		return fmt.Sprintf("checker's %T projects to no kind", t)
	}
	return fmt.Sprintf("disagree: %T, builder %s, checker %s", t, kindTagName(k), kindTagName(pk))
}

// kindTagName is a coarse name for k's shape, for grouping disagreements.
func kindTagName(k kind) string {
	switch {
	case k.def != nil && k.def.genericOf != nil:
		return "generic instance"
	case k.def != nil:
		return "named"
	case k.comp != nil:
		return "structural"
	case k.tag == tagIface:
		return "interface"
	}
	return "scalar " + k.nomi()
}

// openTypeExprCensus starts counting and answers a function that stops and
// reports the counts by cause, with examples.
func openTypeExprCensus() func() string {
	c := &typeExprCensus
	c.Lock()
	c.open, c.lowered, c.seen = true, nil, nil
	c.causes, c.examples = map[string]int{}, map[string][]string{}
	c.Unlock()
	return func() string {
		c.Lock()
		defer c.Unlock()
		causes := make([]string, 0, len(c.causes))
		total := 0
		for cause, n := range c.causes {
			causes = append(causes, cause)
			total += n
		}
		sort.Slice(causes, func(i, j int) bool { return c.causes[causes[i]] > c.causes[causes[j]] })
		var b strings.Builder
		fmt.Fprintf(&b, "typeOf against the recorded type, %d type expressions:\n", total)
		for _, cause := range causes {
			fmt.Fprintf(&b, "  %6d  %s\n", c.causes[cause], cause)
			for _, ex := range c.examples[cause] {
				fmt.Fprintf(&b, "            %s\n", ex)
			}
		}
		c.open, c.lowered, c.seen = false, nil, nil
		return b.String()
	}
}
