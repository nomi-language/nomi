package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// callsByLine is the record of each call fa checked, by the line it is on.
func callsByLine(fa *analysis.FileAnalysis) map[int]analysis.Callee {
	out := map[int]analysis.Callee{}
	for n, rc := range fa.Calls {
		if call, ok := n.(*ast.Call); ok {
			out[call.Line] = rc.Callee
		}
	}
	return out
}

// atTypeArgs is c, a record in a generic body, at the type arguments the
// call use records for its generic callee.
func atTypeArgs(fa *analysis.FileAnalysis, c, use analysis.Callee) analysis.Callee {
	args := use.Ref.CallTypeArgs
	return fa.CalleeAt(c, func(p *analysis.TypeParam_) (analysis.Type, bool) {
		ty, ok := args[p.Name_]
		return ty, ok && ty != nil
	})
}

// wantImplOf fails unless c reaches the impl block for recv, with the
// instance's type as For.
func wantImplOf(t *testing.T, what string, c analysis.Callee, recv string) *ast.ImplBlock {
	t.Helper()
	if c.Kind != analysis.CalleeImpl {
		t.Fatalf("%s: kind %d, want CalleeImpl (%+v)", what, c.Kind, c)
	}
	b, ok := c.Impl.(*ast.ImplBlock)
	if !ok {
		t.Fatalf("%s: Impl %T, want the impl block", what, c.Impl)
	}
	if b.Receiver.TypeString() != recv {
		t.Errorf("%s: the block is for %s, want %s", what, b.Receiver.TypeString(), recv)
	}
	if c.For == nil || analysis.ContainsTypeParam(c.For) {
		t.Errorf("%s: For %v, want the instance's type", what, c.For)
	}
	return b
}

// A membership test `x in c` is the call `Contains.contains(c, x)`, and its
// record is that call's: on a known collection, Contains's impl for it,
// for the collection's type; in a generic body, the interface's function
// for the collection's type, which an instance resolves to the impl.
func TestCallee_MembershipIsACallOfContains(t *testing.T) {
	fa, errs := checkEntry(t, `fn has(xs: List<Int>) -> Bool
    3 in xs
end

fn has_written(xs: List<Int>) -> Bool
    Contains.contains(xs, 3)
end

fn holds<T>(xs: List<T>, x: T) -> Bool where T: Equatable
    x in xs
end

fn holds_int(xs: List<Int>) -> Bool
    holds(xs, 3)
end
`)
	if len(errs) > 0 {
		t.Fatalf("the checker rejects this source: %v", errs)
	}
	byLine := callsByLine(fa)
	in, written := byLine[2], byLine[6]
	b := wantImplOf(t, "3 in xs", in, "List<T>")
	if in.Decl != written.Decl || in.Impl != written.Impl || in.For.String() != written.For.String() {
		t.Errorf("`3 in xs` records %+v, want the record of Contains.contains(xs, 3): %+v", in, written)
	}
	if in.Qualifier.Kind != analysis.QualInterface || in.Method != "contains" {
		t.Errorf("`3 in xs`: qualifier %+v method %q, want Contains.contains", in.Qualifier, in.Method)
	}
	generic := byLine[10]
	if generic.Kind != analysis.CalleeInterface || generic.Impl != nil || generic.For == nil {
		t.Fatalf("`x in xs` in a generic body: %+v, want Contains's function for the collection's type", generic)
	}
	if got := generic.For.String(); got != "List<T>" {
		t.Errorf("`x in xs` in a generic body: For %s, want List<T>", got)
	}
	at := atTypeArgs(fa, generic, byLine[14])
	if wantImplOf(t, "`x in xs` at T = Int", at, "List<T>") != b {
		t.Errorf("`x in xs` at T = Int reaches another block than `3 in xs`")
	}
}

// A type parameter a generic receiver names without a `<T>` clause is a
// type parameter to the record of a call it qualifies, as a function's own
// and a block's written one are: in an interface's impl block (`impl Make
// for Box<A>`) and in the type's own (`impl Box<A>`), the qualifier is the
// parameter and the call is for it, so an instance resolves it.
func TestCallee_ImplBlockTypeParamQualifies(t *testing.T) {
	fa, errs := checkEntry(t, `interface Make
    fn make() -> self
end

impl Make for Int
    fn make() -> Int
        1
    end
end

struct Box<A>
    v: A
end

impl Make for Box<A> where A: Make
    fn make() -> Box<A>
        Box{v: A.make()}
    end
end

impl Box<A>
    fn fresh() -> A where A: Make
        A.make()
    end
end

impl<B> Make for List<B> where B: Make
    fn make() -> List<B>
        [B.make()]
    end
end

fn made<T>() -> T where T: Make
    T.make()
end
`)
	if len(errs) > 0 {
		t.Fatalf("the checker rejects this source: %v", errs)
	}
	byLine := callsByLine(fa)
	atInt := func(p *analysis.TypeParam_) (analysis.Type, bool) {
		return analysis.TypeInt, true
	}
	for _, c := range []struct {
		what  string
		line  int
		param string
	}{
		{"A.make() in impl Make for Box<A>", 17, "A"},
		{"A.make() in impl Box<A>", 23, "A"},
		{"B.make() in impl<B> Make for List<B>", 29, "B"},
		{"T.make() in fn made<T>", 34, "T"},
	} {
		rec := byLine[c.line]
		if rec.Qualifier.Kind != analysis.QualTypeParam || rec.Qualifier.Param == nil || rec.Qualifier.Param.Name != c.param {
			t.Errorf("%s: qualifier %+v, want the type parameter %s", c.what, rec.Qualifier, c.param)
			continue
		}
		if rec.Kind != analysis.CalleeInterface || rec.For == nil || rec.For.String() != c.param {
			t.Errorf("%s: kind %d For %v, want Make's function for %s", c.what, rec.Kind, rec.For, c.param)
			continue
		}
		at := fa.CalleeAt(rec, atInt)
		wantImplOf(t, c.what+" at Int", at, "Int")
		if fd, ok := at.Decl.(*ast.FuncDef); !ok || fd.Name != "make" || !at.InProgram {
			t.Errorf("%s at Int: Decl %T, want the program's fn make", c.what, at.Decl)
		}
	}
}
