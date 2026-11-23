package vm_test

import (
	"bytes"
	"context"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/vm"
	"github.com/nomi-language/nomi/vmhost"
)

// stepBytes answers the bytes one step of a program allocates: files hold
// the program, main.nomi its entry, and each %d in a file is the number of
// steps. It runs the program at two step counts, the least allocation of
// several runs at each, and divides the difference by the difference of the
// counts, so what a run allocates once (loading, printing) cancels out.
func stepBytes(t *testing.T, files map[string]string) float64 {
	t.Helper()
	const low, high = 2000, 12000
	at := func(n int) uint64 {
		dir := t.TempDir()
		for name, src := range files {
			if err := os.WriteFile(filepath.Join(dir, name), []byte(strings.ReplaceAll(src, "%d", fmt.Sprint(n))), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		p, err := vmhost.Load(filepath.Join(dir, "main.nomi"))
		if err != nil {
			t.Fatal(err)
		}
		var out bytes.Buffer
		least := ^uint64(0)
		for range 4 {
			out.Reset()
			runtime.GC()
			var before, after runtime.MemStats
			runtime.ReadMemStats(&before)
			if err := p.Run(context.Background(), &out, nil, false); err != nil {
				t.Fatal(err)
			}
			runtime.ReadMemStats(&after)
			least = min(least, after.TotalAlloc-before.TotalAlloc)
		}
		if got := strings.TrimSpace(out.String()); got == "" {
			t.Fatalf("the program printed nothing:\n%s", files["main.nomi"])
		}
		return least
	}
	lo, hi := at(low), at(high)
	if hi < lo {
		return 0
	}
	return float64(hi-lo) / float64(high-low)
}

// oneFile is a program of one file.
func oneFile(src string) map[string]string { return map[string]string{"main.nomi": src} }

// stepSlack is how many bytes per step one way of writing a loop may
// allocate beyond another that writes the same values in place: a boxed
// Int or a header, never a copy of a path of the collection's tree (some
// hundreds of bytes).
const stepSlack = 48

// requireNear fails unless got allocates at most stepSlack bytes a step
// more than base.
func requireNear(t *testing.T, what string, got, base float64, baseWhat string) {
	t.Helper()
	t.Logf("%s: %.0f B/step; %s: %.0f B/step", what, got, baseWhat, base)
	if got > base+stepSlack {
		t.Errorf("%s allocates %.0f bytes a step, more than %.0f past %s's %.0f", what, got, float64(stepSlack), baseWhat, base)
	}
}

// requireCopyingCostsMore fails unless the copying machine allocates at
// least 200 bytes a step more than the in-place one on files: the counter
// tells a step that copies from one that does not.
func requireCopyingCostsMore(t *testing.T, what string, files map[string]string, inPlace float64) {
	t.Helper()
	t.Setenv(vm.NoInPlaceEnv, "1")
	copying := stepBytes(t, files)
	t.Logf("%s copying: %.0f B/step", what, copying)
	if copying < inPlace+200 {
		t.Errorf("%s allocates %.0f bytes a step copying and %.0f in place: the step does not copy, or the in-place one does", what, copying, inPlace)
	}
}

const vecTail = `import std::io

fn fill(v: Vector<Int>, i: Int, n: Int) -> Vector<Int>
    if i >= n then v else fill(Vector.push(v, i), i + 1, n)
end

fn main()
    io.print(Vector.length(fill(SEED, 0, %d)))
end
`

const vecFold = `import std::io

fn main()
    v = Iter.reduce(0..%d, SEED, STEP)
    io.print(Vector.length(v))
end
`

const setTail = `import std::io

fn fill(s: Set<Int>, i: Int, n: Int) -> Set<Int>
    if i >= n then s else fill(Set.insert(s, i), i + 1, n)
end

fn main()
    io.print(Set.size(fill(SEED, 0, %d)))
end
`

const setFold = `import std::io

fn main()
    s = Iter.reduce(0..%d, SEED, fn acc, x -> Set.insert(acc, x))
    io.print(Set.size(s))
end
`

const lambdaPush = "fn acc, x -> Vector.push(acc, x)"

func seeded(src, seed string) map[string]string {
	return oneFile(strings.ReplaceAll(src, "SEED", seed))
}

func folded(seed, step string) map[string]string {
	return oneFile(strings.ReplaceAll(strings.ReplaceAll(vecFold, "SEED", seed), "STEP", step))
}

// TestInPlace_AnEmptyLiteralStartsAsANonEmptyOneDoes: a Vector or Set
// built up from `Vector[]` or `Set[]`, by tail calls or by a fold, is
// written in place from its first update, as one built up from a literal
// with an element is.
func TestInPlace_AnEmptyLiteralStartsAsANonEmptyOneDoes(t *testing.T) {
	cases := []struct {
		name         string
		empty, fresh map[string]string
	}{
		{"a vector by tail calls", seeded(vecTail, "Vector[]"), seeded(vecTail, "Vector[-1]")},
		{"a vector by a fold", folded("Vector[]", lambdaPush), folded("Vector[-1]", lambdaPush)},
		{"a set by tail calls", seeded(setTail, "Set[]"), seeded(setTail, "Set[-1]")},
		{"a set by a fold", seeded(setFold, "Set[]"), seeded(setFold, "Set[-1]")},
	}
	for _, c := range cases {
		requireNear(t, c.name+" from an empty literal", stepBytes(t, c.empty), stepBytes(t, c.fresh), "from a literal with an element")
	}
	requireCopyingCostsMore(t, "a vector by a fold from Vector[]", cases[1].empty, stepBytes(t, cases[1].empty))
}

// TestInPlace_AFoldStepCostsWhatATailCallDoes: a push or a put in a fold's
// step allocates what the same update does in a tail call, give or take a
// boxed value: running the step as a callback costs no copy of the
// machine per step.
func TestInPlace_AFoldStepCostsWhatATailCallDoes(t *testing.T) {
	const mapTail = `import std::io

fn fill(m: Map<Int, Int>, i: Int, n: Int) -> Map<Int, Int>
    if i >= n then m else fill(Map.put(m, i, i), i + 1, n)
end

fn main()
    io.print(Map.size(fill({}, 0, %d)))
end
`
	const mapFold = `import std::io

fn main()
    m = Iter.reduce(0..%d, {}, fn acc, x -> Map.put(acc, x, x))
    io.print(Map.size(m))
end
`
	requireNear(t, "a push in a fold", stepBytes(t, folded("Vector[-1]", lambdaPush)), stepBytes(t, seeded(vecTail, "Vector[-1]")), "a push in a tail call")
	requireNear(t, "a put in a fold", stepBytes(t, oneFile(mapFold)), stepBytes(t, oneFile(mapTail)), "a put in a tail call")
}
