package irbuild

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/vm"
)

func TestIRIterBody_TourMap(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
fn main()
 [1, 2, 3]
 |> Iter.map(fn n -> n * n)
 |> Iter.to_list()
 |> io.inspect()
end
`, "[1, 4, 9]\n")
}

func TestIRIterBody_CallbackFaultKeepsItsPosition(t *testing.T) {
	verifyIterFault(t, `import std::io
fn main()
 xs = Iter.map([1, 0, 2], fn n ->
  io.print(n)
  10 / must NonZeroInt.option_from(n)
 end)
 io.print("created")
 io.inspect(Iter.to_list(xs))
end
`, "line 5: `NonZeroInt.option_from(n)` found nothing", "created\n1\n0\n")
}

func verifyIterFault(t *testing.T, src, fault, output string) {
	t.Helper()
	path := filepath.Join(t.TempDir(), "main.nomi")
	if err := os.WriteFile(path, []byte(src), 0600); err != nil {
		t.Fatal(err)
	}
	p, err := Analyze(path)
	if err != nil {
		t.Fatal(err)
	}
	res, _, err := GenerateIR(p)
	if err != nil {
		t.Fatal(err)
	}
	var entry *ir.Module
	for _, mod := range res.IR {
		for _, f := range mod.Funcs() {
			if f.Name() == "main" {
				entry = mod
			}
		}
	}
	if entry == nil {
		t.Fatal("main was not retained")
	}
	var out bytes.Buffer
	_, err = vm.NewProgram(entry, res.IRModules(), &out).Run("main")
	if err == nil || !strings.Contains(err.Error(), fault) || out.String() != output {
		t.Fatalf("VM fault: %v; output %q", err, out.String())
	}
	if got := goldenReference(t, path); got.exit == 0 || got.stdout != out.String() || !strings.Contains(got.stderr, fault) {
		t.Fatalf("callback fault mismatch: %s", got)
	}
}
func TestIRIterBody_LazyRepeatableAndCaptured(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
fn source() -> List<Int>
    io.print("source")
    [1, 2]
end
fn main()
 offset = 10
 xs = Iter.map(source(), fn n ->
     io.print(n)
     n + offset
 end)
 io.print("created")
 io.inspect(Iter.to_list(xs))
 io.inspect(Iter.to_list(xs))
end
`, "source\ncreated\n1\n2\n[11, 12]\n1\n2\n[11, 12]\n")
}

func TestIRIterBody_ListIdentityAndEmptyMap(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
fn empty() -> List<Int>
    []
end
fn size(_xs: List<Int>, n: Int) -> Int
    n
end
fn after() -> Int
    io.print("after")
    9
end
fn main()
 xs = [1, 2]
 io.print(size(Iter.to_list(xs), after()))
 io.inspect(Iter.to_list(Iter.map(empty(), fn n ->
     io.print(n)
     n + 1
 end)))
 io.inspect(Iter.to_list(Iter.map(Iter.map(xs, fn n -> n + 1), fn n -> "item ${n}")))
end
`, "after\n9\n[]\n[\"item 2\", \"item 3\"]\n")
}

// A Map whose values are Maps is an iteration source like any other map.
func TestIRIterBody_NestedMapSourceRuns(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
fn main()
    io.inspect(Iter.to_list(Iter.map({1 => {2 => 3}}, fn p -> p.first + 1)))
end
`, "[2]\n")
}

func TestIRIterBody_CallbackReturnKeepsMapping(t *testing.T) {
	verifyLambdaProgram(t, `import std::io
fn main()
 mapped = [1, 2, 3, 4, 5]
 |> Iter.map(fn x ->
  if x == 3 then return 300
  x * 10
 end)
 |> Iter.to_list()
 io.inspect(mapped)
end
`, "[10, 20, 300, 40, 50]\n")
}
