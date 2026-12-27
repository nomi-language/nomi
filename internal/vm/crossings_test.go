package vm_test

import (
	"maps"
	"os"
	"path/filepath"
	"testing"

	"github.com/nomi-language/nomi/internal/vm"
)

// crossingsProgram makes five rounds of each crossing the machine has a
// compiled form for: reads that fuse (Vector.get, Map.get, a Bytes read), a
// default taken from registers, collections written in place, an adapter
// over registers, and a deferred crossing, which no bytecode makes.
const crossingsProgram = `import std::io

fn down(n: Int, v: Vector<Int>, m: Map<Int, Int>, data: Bytes) -> Int
    if n < 1 then
        Vector.length(v) + Map.size(m)
    else
        x = Vector.get(v, 1) |> Option.with_default(-1)
        y = Map.get(m, n) |> Option.with_default(-1)
        z = Bytes.uint8_at(data, 1) |> Option.with_default(-1)
        w = must Vector.set(v, 0, x + y + z)
        down(n - 1, Vector.push(w, n), Map.put(m, n, String.length("abc")), data)
    end
end

fn note(n: Int)
    defer io.print("done")
    down(n, Vector[1, 2, 3], {}, Bytes.from_list([1, 2, 3])) |> io.print()
end

fn main()
    note(5)
end
`

// A watched machine counts every crossing the program makes, those the
// machine otherwise answers with no call among them.
func TestCrossings_CountsEveryCall(t *testing.T) {
	p := depthProgram(t, crossingsProgram)
	listing, err := p.Disassemble("down")
	if err != nil {
		t.Fatal(err)
	}
	if ops := opcodesOf(listing); !ops["hostm"] || !ops["defaultm"] {
		t.Fatalf("a plain machine takes no fast path here, so this counts only the calls it makes anyway:\n%s", listing)
	}

	path := filepath.Join(t.TempDir(), "main.nomi")
	if err := os.WriteFile(path, []byte(crossingsProgram), 0o644); err != nil {
		t.Fatal(err)
	}
	var crossings vm.Crossings
	vmWatch = crossings.Watch
	defer func() { vmWatch = nil }()
	defer vm.NoFastPaths()()
	got, reason := vmRun(path)
	if reason != "" {
		t.Fatal(reason)
	}
	if want := "13\ndone\n"; got != want {
		t.Errorf("the watched run printed %q, want %q", got, want)
	}
	want := map[string]int64{
		"Vector.get": 5, "Map.get": 5, "bytes.Bytes.uint8_at": 5, "Option.with_default": 15,
		"Vector.set": 5, "Vector.push": 5, "Map.put": 5, "strings.String.length": 5,
		"Vector.length": 1, "Map.size": 1, "bytes.Bytes.from_list": 1, "io.print": 2,
	}
	if calls := crossings.Calls(); !maps.Equal(calls, want) {
		t.Errorf("counted %v\nwant %v", calls, want)
	}
}
