package vm_test

import (
	"bytes"
	"context"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/vm"
	"github.com/nomi-language/nomi/vmhost"
)

// inPlaceChain builds a literal and updates it three times per activation:
// every update is its base's last use.
const inPlaceChain = `import std::io

struct P
    x: Int
    y: Int
    z: Int
end

fn build(n: Int) -> Int
    p = P{x: n, y: 0, z: 0}
    q = {..p, y: n}
    r = {..q, z: n}
    s = {..r, x: 0}
    s.x + s.y + s.z
end

fn down(n: Int, acc: Int) -> Int
    if n < 1 then acc else down(n - 1, acc + build(n))
end

fn main()
    down(%d, 0) |> io.print()
end
`

// TestInPlace_AChainOfUpdatesAllocatesItsLiteral: a literal updated three
// times allocates once, for the literal; copying, each update allocates its
// clone too.
func TestInPlace_AChainOfUpdatesAllocatesItsLiteral(t *testing.T) {
	if per := allocsPerActivation(t, inPlaceChain); per > 1.1 {
		t.Errorf("a literal and three updates of it allocate %.2f times, want 1 (the literal)", per)
	}
	t.Setenv(vm.NoInPlaceEnv, "1")
	if per := allocsPerActivation(t, inPlaceChain); per < 3.9 || per > 4.1 {
		t.Errorf("with %s set, a literal and three updates allocate %.2f times, want 4", vm.NoInPlaceEnv, per)
	}
}

// TestInPlace_TheUpdatesCompileInPlace: build's three updates compile to
// opUpdateIn (`update!`) on a plain machine, and to opUpdate on a debug
// machine, whose stopped frames show variables past their last use.
func TestInPlace_TheUpdatesCompileInPlace(t *testing.T) {
	p, err := vmhost.LoadSource("main", strings.Replace(inPlaceChain, "%d", "3", 1))
	if err != nil {
		t.Fatal(err)
	}
	listing, err := p.Disassemble("build")
	if err != nil {
		t.Fatal(err)
	}
	if got := strings.Count(listing, " update! "); got != 3 {
		t.Errorf("build compiles %d updates in place, want 3:\n%s", got, listing)
	}
	restore := vm.DebugEveryMachine()
	defer restore()
	listing, err = p.Disassemble("build")
	if err != nil {
		t.Fatal(err)
	}
	if strings.Contains(listing, " update! ") || strings.Count(listing, " update ") != 3 {
		t.Errorf("a debug machine's build does not copy at each update:\n%s", listing)
	}
}

// TestInPlace_AnAliasedBaseKeepsItsValue: a base read after its update, a
// base captured by a lambda, one stored in a list and one passed to a call
// keep their fields, and an update of a value the next statement reads
// leaves it whole; the output is the same in place and copying.
func TestInPlace_AnAliasedBaseKeepsItsValue(t *testing.T) {
	const src = `import std::io

struct P
    x: Int
    y: Int
end

fn show(p: P) -> String
    "${p.x},${p.y}"
end

fn main()
    p = P{x: 1, y: 2}
    q = {..p, x: 10}
    io.print("${show(p)} ${show(q)}")

    c = P{x: 3, y: 4}
    f = fn n: Int -> n + c.x
    d = {..c, x: 30}
    io.print("${f(0)} ${show(d)}")

    l = P{x: 5, y: 6}
    ls = [l]
    m = {..l, y: 60}
    io.inspect(ls)
    io.print(show(m))

    a = P{x: 7, y: 8}
    before = show(a)
    b = {..a, x: 70}
    io.print("${before} ${show(a)} ${show(b)}")

    r = if p.x > 0 then {..q, y: 20} else q
    io.print("${show(q)} ${show(r)}")
end
`
	const want = "1,2 10,2\n3 30,4\n[P{x: 5, y: 6}]\n5,60\n7,8 7,8 70,8\n10,2 10,20\n"
	run := func() string {
		p, err := vmhost.LoadSource("main", src)
		if err != nil {
			t.Fatal(err)
		}
		var out bytes.Buffer
		if err := p.Run(context.Background(), &out, nil, false); err != nil {
			t.Fatal(err)
		}
		return out.String()
	}
	if got := run(); got != want {
		t.Errorf("in place:\n%s\nwant:\n%s", got, want)
	}
	t.Setenv(vm.NoInPlaceEnv, "1")
	if got := run(); got != want {
		t.Errorf("copying:\n%s\nwant:\n%s", got, want)
	}
}
