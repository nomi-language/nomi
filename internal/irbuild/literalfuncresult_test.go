package irbuild

import "testing"

// A typed literal whose handler answers a function: the literal's value is
// that function, which a call then runs. The handler's result had to be a
// retained plain value, so a function result declined.
func TestLiteralFuncResult_Runs(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	irRunSource(t, "import\n"+"    std::io\n"+"    std::literals.{Fragment, Literal}\n"+"end\n"+"\n"+"type Adder end\n"+"\n"+"impl Literal for Adder\n"+"    fn from_fragments(fragments: List<Fragment<Int>>) -> (Int) -> Int\n"+"        n = fragments |> Iter.map(fn f -> case f\n"+"            Fragment.Static(s) -> String.length(s)\n"+"            Fragment.Dynamic(d) -> d\n"+"        end) |> Iter.reduce(0, fn acc, x -> acc + x)\n"+"        fn x -> x + n\n"+"    end\n"+"end\n"+"\n"+"fn main()\n"+"    f = Adder\"add\"\n"+"    io.print(\"${f(1)}\")\n"+"    g = Adder\"a${10}b\"\n"+"    io.print(\"${g(1)}\")\n"+"    h = Adder`raw`\n"+"    io.print(\"${h(0)}\")\n"+"end\n", "4\n13\n3\n")
}
