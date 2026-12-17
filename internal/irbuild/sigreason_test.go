package irbuild

import (
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
)

// TestSigReason_NamesAReasonForExactlyWhatTypeOfRefuses is the drift pin on the
// deliberate duplication between typeOf and typeRefusal.
//
// typeRefusal walks the same four naming forms typeOf does, in the same order,
// and does not share code with it — threading a reason string through typeOf
// would allocate on a path that runs for every annotation in every module to
// carry something almost nothing reads. The cost of that choice is that the two
// can disagree, and a disagreement is SILENT in both directions: a type typeOf
// refuses and typeRefusal calls fine vanishes from the tally, and a type typeOf
// accepts and typeRefusal calls broken never fires at all but would if any
// caller changed order.
//
// So this drives both over one corpus of annotations and requires the answers
// to be complements. It is a property, not a table: adding a form to typeOf
// without adding it here fails without anybody remembering to update a list.
func TestSigReason_NamesAReasonForExactlyWhatTypeOfRefuses(t *testing.T) {
	src := `import std::io
import std::literals.Literal
import std::html
import std::html.Html

struct Point
  x: Int
  y: Int
end

interface Speaker
  fn speak(s: self) -> String
end

impl Speaker for Point
  fn speak(s: Point) -> String
      _ = s
    "point"
  end
end

pub enum Owner.Nested
  A
  B Int
end

// Handler is a LOWERED row: a module-level alias is transparent (typealias.go).
// u: Literal<Int, Int> is a LOWERED row too, a boxed generic interface. w: Html
// supplies the refused half: a std type with no representation here, and x
// is the same type named through its module's qualifier.
typealias Handler (String) -> String

fn every(
  _a: Int,
  _b: Float,
  _c: String,
  _d: Bool,
  _e: Point,
  _f: List<Int>,
  _g: List<Point>,
  _h: Map<String, Int>,
  _i: (Int, String),
  _j: (Int) -> String,
  _k: Option<Int>,
  _l: Result<Int, String>,
  _m: Speaker,
  _n: Owner.Nested,
  _o: Ordering,
  _p: Decimal,
  _r: Handler,
  _s: {x: Int},
  _t: List<Ordering>,
  _u: Literal<Int, Int>,
  _v: Iter<Int>,
  _w: Html,
  _x: html.Html
) -> Int
  0
end

fn main()
  io.print("x")
end
`
	p, err := AnalyzeSource("main", src)
	if err != nil {
		t.Fatalf("front end rejected the witness: %v", err)
	}
	g := probeGen(t, p)

	var checked, refused int
	for _, n := range p.Modules[0].Nodes {
		fd, isFunc := n.(*ast.FuncDef)
		if !isFunc || fd.Name != "every" {
			continue
		}
		for _, prm := range fd.Params {
			checked++
			k := g.typeOf(prm.TypeAnnotation)
			construct, detail, named := g.typeRefusal(prm.TypeAnnotation)
			switch {
			case k == kindInvalid && !named:
				t.Errorf("%s: typeOf refused %s and typeRefusal named no reason — "+
					"the gap would vanish from the tally",
					prm.Name, prm.TypeAnnotation.TypeString())
			case k != kindInvalid && named:
				t.Errorf("%s: typeOf lowered %s to %s and typeRefusal called it %q (%s) — "+
					"a reason for a type that has none fires the moment a caller reorders",
					prm.Name, prm.TypeAnnotation.TypeString(), k.nomi(), construct, detail)
			case k == kindInvalid:
				refused++
				if construct == "" || detail == "" {
					t.Errorf("%s: a reason must name a construct AND an operand, got %q / %q",
						prm.Name, construct, detail)
				}
				// A std type named through its module's qualifier is the
				// type its bare name is, and is refused for the same reason.
				if (prm.Name == "_w" || prm.Name == "_x") && (construct != "stdlib type" || detail != "std/html.Html") {
					t.Errorf("%s: %s refused as %q (%s), want \"stdlib type\" (std/html.Html)",
						prm.Name, prm.TypeAnnotation.TypeString(), construct, detail)
				}
			}
		}
	}
	if checked != 23 {
		t.Fatalf("expected to check 23 parameters, checked %d", checked)
	}
	// Both halves must be non-empty or the property is vacuous: a typeRefusal
	// that named everything would pass the first arm, and one that named
	// nothing would pass the second.
	if refused == 0 || refused == checked {
		t.Fatalf("the witness must contain BOTH lowered and refused annotations; %d of %d refused",
			refused, checked)
	}
}

// probeGen builds a module's gen far enough to answer type questions, without
// emitting anything. The same construction inferred_test.go uses, plus the
// interface and mirror tables typeRefusal reads.
func probeGen(t *testing.T, p *Program) *gen {
	t.Helper()
	holdNamesForTest(p)
	g := newGen(&p.Modules[0], "nomimod0", nil, nil, -1, nil)
	g.declareTypes()
	return g
}
