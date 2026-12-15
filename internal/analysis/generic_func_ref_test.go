package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A generic function named as a value is instantiated against the function
// type its position expects, as a call instantiates it from its arguments.
func TestGenericFuncRef_InstantiatedAgainstExpectedType(t *testing.T) {
	cases := map[string]string{
		"stdlib io.print into Iter.each": `import std::io
fn main()
  ["x", "y"] |> Iter.each(io.print)
end`,
		"user generic into Iter.map": `import std::io
fn ident<T>(x: T) -> T
  x
end
fn main()
  [1, 2] |> Iter.map(ident) |> Iter.each(io.print)
end`,
		"bounded generic at a type meeting the bound": `import std::io
fn show<T>(x: T) -> String where T: Display
  Display.to_string(x)
end
fn main()
  [1, 2] |> Iter.map(show) |> Iter.each(io.print)
end`,
		"annotated binding": `import std::io
fn ident<T>(x: T) -> T
  x
end
fn main()
  f: (Int) -> Int = ident
  io.print(f(1))
end`,
		"non-generic parameter": `import std::io
fn ident<T>(x: T) -> T
  x
end
fn apply(f: (Int) -> Int, x: Int) -> Int
  f(x)
end
fn main()
  io.print(apply(ident, 7))
end`,
		"generic body passes its own type parameter on": `import std::io
fn ident<T>(x: T) -> T
  x
end
fn same<U>(xs: List<U>) -> List<U>
  xs |> Iter.map(ident) |> Iter.to_list()
end
fn main()
  io.print(same([1]))
end`,
	}
	for name, src := range cases {
		t.Run(name, func(t *testing.T) {
			expectClean(t, checkWithStdlib(src))
		})
	}
}

// With no expected function type, nothing picks the instance: the reference
// is rejected and asks for an annotation.
func TestGenericFuncRef_NothingConstrainsTheTypeParameter(t *testing.T) {
	cases := map[string]struct{ src, want string }{
		"unannotated binding": {`fn ident<T>(x: T) -> T
  x
end
fn main()
  f = ident
  f(1)
end`, "cannot infer type parameter T of generic function 'ident' used as a value"},
		"expected type leaves T open": {`fn make<T>() -> List<T>
  []
end
fn run<B>(f: () -> B) -> B
  f()
end
fn main()
  run(make)
end`, "cannot infer type parameter T of generic function 'make' used as a value"},
		"interface function, unannotated binding": {`fn main()
  f = Display.to_string
  f(1)
end`, "cannot infer type parameter self of generic function 'Display.to_string' used as a value"},
	}
	for name, c := range cases {
		t.Run(name, func(t *testing.T) {
			expectErrorContaining(t, checkWithStdlib(c.src), c.want)
		})
	}
}

// The bound is checked at the instantiation, as a call checks it.
func TestGenericFuncRef_BoundCheckedAtInstantiation(t *testing.T) {
	src := `import std::io
struct Opaque
  n: Int
end
fn show<T>(x: T) -> String where T: Display
  Display.to_string(x)
end
fn main()
  [Opaque{n: 1}] |> Iter.map(show) |> Iter.each(io.print)
end`
	expectErrorContaining(t, checkWithStdlib(src), "Opaque does not implement Display (required by `where T: Display`)")
}

// An expected type of the wrong shape is a mismatch, not an inference failure.
func TestGenericFuncRef_WrongShapeIsAMismatch(t *testing.T) {
	src := `fn ident<T>(x: T) -> T
  x
end
fn main()
  f: (Int) -> String = ident
end`
	errs := checkWithStdlib(src)
	if len(errs) == 0 {
		t.Fatal("the front end admits ident as (Int) -> String")
	}
	for _, e := range errs {
		if strings.Contains(e.Message, "cannot infer") {
			t.Fatalf("a shape mismatch reported as an inference failure: %s", e.Message)
		}
	}
}

// An interface function named as a value is instantiated against the expected
// function type: its `self` is solved from the position, and the instantiated
// signature is recorded on the reference for the IR builder to read.
func TestGenericFuncRef_InterfaceFunctionValueRecordsTheInstance(t *testing.T) {
	fa, errs := checkSourceWithStdlib(`
fn f() -> List<String>
    [1, 2] |> Iter.map(Display.to_string) |> Iter.to_list()
end
`)
	expectNoStdlibErrors(t, errs)
	var ref *analysis.Symbol
	for pos, sym := range fa.References {
		if sym.Name == "to_string" && pos.Line == 3 {
			ref = sym
		}
	}
	if ref == nil {
		t.Fatal("no reference recorded at Display.to_string")
	}
	ft, ok := ref.CallType.(*analysis.FuncType)
	if !ok || ft.String() != "(Int) -> String" {
		t.Fatalf("Display.to_string's recorded instance is %v, want (Int) -> String", ref.CallType)
	}
}

// hasTwiceDecls implements a generic interface for one type at two type
// arguments, so a value of its function names an impl only once the
// interface's argument is known too.
const hasTwiceDecls = `
interface Has<T>
    fn count_of(value: self, x: T) -> Int
end

struct Ring
    r: Int
end

impl Has<Int> for Ring
    fn count_of(g: Ring, x: Int) -> Int
        g.r + x
    end
end

impl Has<String> for Ring
    fn count_of(g: Ring, x: String) -> Int
        g.r + String.length(x)
    end
end
`

// An interface function named as a value where the expected function type
// fixes its receiver and the interface's arguments records the interface
// instance it goes through, as its call does, so the impl it reaches is
// the one of those arguments.
func TestGenericFuncRef_InterfaceValueRecordsItsInterfaceInstance(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"an annotated binding", "    d: (Ring, String) -> Int = Has.count_of\n    d(Ring{r: 1}, \"ab\")\n", "Has<String>"},
		{"an argument", "    apply(Has.count_of)\n", "Has<String>"},
		{"the other instance", "    c: (Ring, Int) -> Int = Has.count_of\n    c(Ring{r: 1}, 2)\n", "Has<Int>"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := hasTwiceDecls + "\nfn apply(f: (Ring, String) -> Int) -> Int\n    f(Ring{r: 1}, \"ab\")\nend\n\nfn demo() -> Int\n" + tc.body + "end\n"
			fa, errs := checkSourceWithStdlib(src)
			if len(errs) > 0 {
				t.Fatalf("the front end rejects it: %v", errs)
			}
			var ref *analysis.Symbol
			for _, sym := range fa.References {
				if sym.Name == "count_of" && sym.CallType != nil {
					ref = sym
				}
			}
			if ref == nil {
				t.Fatal("no instantiated reference recorded at Has.count_of")
			}
			if ref.CallInterface == nil || ref.CallInterface.String() != tc.want {
				t.Fatalf("Has.count_of goes through %v, want %s", ref.CallInterface, tc.want)
			}
		})
	}
}

// Where nothing fixes the receiver, an interface function named as a value
// is still refused, under its code.
func TestGenericFuncRef_AnInterfaceValueNothingFixesIsRefused(t *testing.T) {
	errs := checkWithStdlib(hasTwiceDecls + "\nfn main()\n    f = Has.count_of\n    _ = f\nend\n")
	want := "cannot infer type parameter self, T of generic function 'Has.count_of' used as a value"
	for _, e := range errs {
		if e.Code == analysis.UninstantiatedFuncRefCode {
			if !strings.Contains(e.Message, want) {
				t.Fatalf("the error under %s says %q, want it to contain %q", e.Code, e.Message, want)
			}
			return
		}
	}
	t.Fatalf("no %s error among %v", analysis.UninstantiatedFuncRefCode, errs)
}

// A function a type parameter's bound declares, named as a value (`T.show`),
// records the signature it is typed by and the bound it goes through, as
// its call does, for an instance to name the impl it reaches.
func TestGenericFuncRef_ATypeParameterFunctionValueRecordsItsSignature(t *testing.T) {
	fa, errs := checkSourceWithStdlib(`
interface Show
    fn show(value: self) -> String
end

fn shows<T>(xs: List<T>) -> List<String> where T: Show
    Iter.map(xs, T.show) |> Iter.to_list()
end
`)
	if len(errs) > 0 {
		t.Fatalf("the front end rejects it: %v", errs)
	}
	var ref *analysis.Symbol
	for pos, sym := range fa.References {
		if sym.Name == "show" && pos.Line == 7 {
			ref = sym
		}
	}
	if ref == nil {
		t.Fatal("no reference recorded at T.show")
	}
	if ft, ok := ref.CallType.(*analysis.FuncType); !ok || ft.String() != "(T) -> String" {
		t.Fatalf("T.show is recorded as %v, want (T) -> String", ref.CallType)
	}
	if ref.CallInterface == nil || ref.CallInterface.Name != "Show" {
		t.Fatalf("T.show goes through %v, want the bound Show", ref.CallInterface)
	}
}
