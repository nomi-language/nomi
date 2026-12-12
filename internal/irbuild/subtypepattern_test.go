package irbuild

import (
	"bytes"
	"os"
	"path/filepath"
	"testing"

	"github.com/nomi-language/nomi/internal/vm"
)

// A pattern the checker records as testing a subtype (spec §4 *Subtype
// patterns*) lowers to the subtype's checks, each `option_from` the record
// names, and then matches its payload against the value itself: over the
// base and over another subtype, a generic subtype at the instance's type
// argument, an intersection made of two tests, and inside an alternative of
// an `or`, where the name the builder reads the value by is declared in the
// alternative. Nothing declines.
func TestSubtypePattern_ATestLowersToTheSubtypesChecks(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	path := filepath.Join(t.TempDir(), "main.nomi")
	src := `import std::io

subtype Even Int
    when fn n -> Int.remainder(n, 2) == 0
end

subtype Port Int
    when fn port -> port >= 1 and port <= 65535
end

subtype Short<T> List<T>
    when fn xs -> List.length(xs) < 3
end

fn half(n: Even) -> Int
    n / 2
end

fn open(port: Even and Port) -> Int
    port
end

fn halve(n: Int) -> Int
    case n
        Even(e) -> half(e)
        _       -> n
    end
end

fn serve(even: Even) -> Int
    case even
        Port(_) as port -> open(port)
        _               -> -1
    end
end

fn few<T>(xs: List<T>) -> Int
    case xs
        Short(short) -> List.length(short)
        _            -> -1
    end
end

fn either(n: Int) -> String
    case n
        Port(_) or Even(_) -> "one of them"
        _                  -> "neither"
    end
end

fn main()
    io.print("${halve(10)} ${halve(7)}")
    io.print("${serve(Even(80))} ${serve(Even(0))}")
    io.print("${few([1, 2])} ${few(["a", "b", "c"])}")
    io.print("${either(7)} ${either(-2)} ${either(-3)}")
end
`
	if err := os.WriteFile(path, []byte(src), 0o600); err != nil {
		t.Fatal(err)
	}
	p, err := Analyze(path)
	if err != nil {
		t.Fatalf("the front end rejects the fixture, so nothing below is tested: %v", err)
	}
	declined := map[string]string{}
	p.Declines.Observed = func(fn, reason string) { declined[fn] = reason }
	res, _, err := GenerateIR(p)
	if err != nil {
		t.Fatal(err)
	}
	if len(declined) > 0 {
		t.Fatalf("the builder declined: %v", declined)
	}
	for _, m := range res.IR {
		if m.Name() != path {
			continue
		}
		var out bytes.Buffer
		if _, err := vm.NewProgram(m, res.IRModules(), &out).Run("main"); err != nil {
			t.Fatalf("the VM could not run it: %v", err)
		}
		want := "5 7\n80 -1\n2 -1\none of them one of them neither\n"
		if out.String() != want {
			t.Fatalf("VM:\n%s\nwant:\n%s", out.String(), want)
		}
		return
	}
	t.Fatal("the fixture retained nothing")
}
