package irbuild

import (
	"testing"

	"github.com/nomi-language/nomi/internal/ir"
)

// An interface call runs beside a struct whose field holds a Map of
// function values.
func TestIRInterfaceCall_BesideAFunctionMapFieldRuns(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
type Token end
struct Point
    x: Int
end
struct Outer
  p: List<Point>
  hooks: Map<String, (Int) -> Int> = {}
end
interface Named
    fn name(value: self) -> String
end
impl Named for Token
    fn name(value: Token) -> String
        _ = value
        "token"
    end
end
fn main()
    io.print(Named.name(Token))
    io.inspect(Outer{p: [Point{x: 1}]})
end
`, "token\nOuter{p: [Point{x: 1}], hooks: {}}\n")
}

// An interface-typed parameter is an existential: the call through it is a
// DISPATCHED call selected by the runtime type, never a direct call to one
// implementation, and it prints the expected output.
func TestIRInterfaceCall_ErasedReceiverDispatches(t *testing.T) {
	src := `import std::io
type Token end
struct Box
    n: Int
end
interface Named
    fn name(value: self) -> String
end
impl Named for Token
    fn name(value: Token) -> String
        _ = value
        "token"
    end
end
impl Named for Box
    fn name(value: Box) -> String
        "box " + Int.to_string(value.n)
    end
end
fn describe(value: Named) -> String
    Named.name(value)
end
fn main()
 io.print(describe(Token))
 io.print(describe(Box{n: 2}))
end
`
	p, err := AnalyzeSource("main.nomi", src)
	if err != nil {
		t.Fatal(err)
	}
	got, _, err := GenerateIR(p)
	if err != nil {
		t.Fatal(err)
	}
	found := false
	for _, mod := range got.IR {
		for _, f := range mod.Funcs() {
			if f.Name() != "describe" {
				continue
			}
			found = true
			for _, b := range f.Blocks() {
				for _, in := range b.Instrs() {
					if c, isCall := in.(*ir.Call); isCall && c.Form() != ir.CalleeDispatched {
						t.Fatalf("describe calls %s, not a dispatched call", c)
					}
				}
			}
		}
	}
	if !found {
		t.Fatal("describe was not retained")
	}
	verifyLambdaProgram(t, src, "token\nbox 2\n")
}
