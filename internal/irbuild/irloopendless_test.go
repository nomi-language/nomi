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

// An `Iter.loop` with no `break` never reaches its exit. The builder makes it
// the tail of its block, lowers nothing after it, and ends the exit in a jump
// to itself. These programs leave such a loop by a trap, which the VM and
// `nomi run` report at the trapping line after the exact output before it.

// verifyEndlessTrap runs src's main on the VM and through the `nomi run`
// command, and requires both to print output and then stop with fault.
func verifyEndlessTrap(t *testing.T, src, fault, output string) {
	t.Helper()
	path := filepath.Join(t.TempDir(), "main.nomi")
	if err := os.WriteFile(path, []byte(src), 0600); err != nil {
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
	var entry *ir.Module
	for _, mod := range res.IR {
		for _, f := range mod.Funcs() {
			if f.Name() == "main" {
				entry = mod
			}
		}
	}
	if entry == nil {
		t.Fatalf("main was not retained (declines: %v)", declined)
	}
	var out bytes.Buffer
	booted, err := vm.NewProgram(entry, res.IRModules(), &out).Boot()
	if err != nil {
		t.Fatal(err)
	}
	_, err = booted.Run("main")
	if err == nil || !strings.Contains(err.Error(), fault) || out.String() != output {
		t.Fatalf("VM: error %v, output %q; want %q then %q (declines: %v)", err, out.String(), output, fault, declined)
	}
	if got := vmReference(path); got.exit == 0 || got.stdout != output || !strings.Contains(got.stderr, fault) {
		t.Fatalf("vm command: %s; want output %q then %q", got, output, fault)
	}
}

func TestIRLoopEndless_WorkerLoopEndsByATrap(t *testing.T) {
	// The tour's worker shape: a stateless loop that takes the next job and
	// goes round, as `fn main`'s last statement.
	verifyEndlessTrap(t, `import
    std::channels.{Channel, Receiver, Sender}
    std::io
end

fn work(n: Int)
    io.print("job ${n}")
    io.print(10 / must NonZeroInt.option_from(3 - n))
end

fn main()
    jobs: Channel<Int> = Channel.buffered(4)
    Iter.each([0, 1, 2, 3], fn n ->
        _ = Sender.send(jobs.sender, n)
    end)
    io.print("start")
    Iter.loop(fn ->
        case Receiver.receive(jobs.receiver)
            Some(n) -> work(n)
            None -> Unit
        end
    end)
end
`, "line 8: `NonZeroInt.option_from(3 - n)` found nothing", "start\njob 0\n3\njob 1\n5\njob 2\n10\njob 3\n")
}

func TestIRLoopEndless_ReturnAndContinueGoRound(t *testing.T) {
	// `return v` in the callback is the next state and `continue` keeps it,
	// so neither leaves the loop.
	verifyEndlessTrap(t, `import std::io

fn main()
    _ = Iter.loop(0, fn n ->
        io.print("n ${n}")
        if n < 2 then return n + 1
        if n == 2 then
            io.print("two")
            return 5
        end
        io.print(10 / must NonZeroInt.option_from(n - 5))
        continue
    end)
end
`, "line 11: `NonZeroInt.option_from(n - 5)` found nothing", "n 0\nn 1\nn 2\ntwo\nn 5\n")
}

func TestIRLoopEndless_ValuePositions(t *testing.T) {
	// The loop as a function's Int tail, as a binding ending a function,
	// as an operand after one evaluated first, as a `case`
	// arm and an `if` branch, as the tail of an outer loop's body, and as a
	// `concurrent` body's tail. Arms that do not loop still answer.
	for name, call := range map[string]struct{ main, fault, output string }{
		"tail": {"io.print(arm(4))\n    io.print(branch(True))\n    io.print(count(5))",
			"line 6: `NonZeroInt.option_from(limit - n)` found nothing", "40\n7\ncount 0\n2\ncount 1\n2\ncount 2\n3\ncount 3\n5\ncount 4\n10\ncount 5\n"},
		"bound":      {"bound()", "line 14: `NonZeroInt.option_from(2 - n)` found nothing", "bound 1\n10\nbound 2\n"},
		"operand":    {"io.print(operand())", "line 26: `NonZeroInt.option_from(n)` found nothing", "first\n"},
		"arm":        {"io.print(arm(0))", "line 34: `NonZeroInt.option_from(n)` found nothing", ""},
		"branch":     {"io.print(branch(False))", "line 46: `NonZeroInt.option_from(n)` found nothing", ""},
		"nested":     {"nested()", "line 58: `NonZeroInt.option_from(3 - j)` found nothing", "outer 0\nouter 1\ninner 1\n5\ninner 2\n10\ninner 3\n"},
		"concurrent": {"io.print(conc())", "line 68: `NonZeroInt.option_from(n)` found nothing", "conc\n5\n10\n"},
	} {
		t.Run(name, func(t *testing.T) {
			verifyEndlessTrap(t, endlessPositions(call.main), call.fault, call.output)
		})
	}
}

// endlessPositions is TestIRLoopEndless_ValuePositions's program with main
// running only body.
func endlessPositions(body string) string {
	return `import std::io

fn count(limit: Int) -> Int
    Iter.loop(0, fn n ->
        io.print("count ${n}")
        io.print(10 / must NonZeroInt.option_from(limit - n))
        n + 1
    end)
end

fn bound()
    _x = Iter.loop(1, fn n ->
        io.print("bound ${n}")
        io.print(10 / must NonZeroInt.option_from(2 - n))
        n + 1
    end)
end

fn noisy(label: String) -> Int
    io.print(label)
    1
end

fn operand() -> Int
    noisy("first") + Iter.loop(0, fn n ->
        io.print(10 / must NonZeroInt.option_from(n))
        n
    end)
end

fn arm(x: Int) -> Int
    case x
        0 -> Iter.loop(0, fn n ->
            io.print(10 / must NonZeroInt.option_from(n))
            n
        end)
        _ -> x * 10
    end
end

fn branch(flag: Bool) -> Int
    if flag then
        return 7
    else
        Iter.loop(0, fn n ->
            io.print(10 / must NonZeroInt.option_from(n))
            n
        end)
    end
end

fn nested()
    _ = Iter.loop(0, fn i ->
        io.print("outer ${i}")
        if i < 1 then return i + 1
        Iter.loop(i, fn j ->
            io.print("inner ${j}")
            io.print(10 / must NonZeroInt.option_from(3 - j))
            j + 1
        end)
    end)
end

fn conc() -> Int
    concurrent _scope
        io.print("conc")
        Iter.loop(2, fn n ->
            io.print(10 / must NonZeroInt.option_from(n))
            n - 1
        end)
    end
end

fn main()
    ` + body + `
end
`
}

func TestIRLoopEndless_InALambda(t *testing.T) {
	// A lambda whose body ends in the loop, one that discards it, and one
	// whose earlier `return` settles its result.
	verifyEndlessTrap(t, `import std::io

fn main()
    spin = fn limit: Int -> Iter.loop(0, fn n ->
        io.print("spin ${n}")
        if n == limit then io.print(1 / must NonZeroInt.option_from(n - limit))
        n + 1
    end)
    drop = fn label: String ->
        io.print(label)
        _ = Iter.loop(0, fn n ->
            io.print(10 / must NonZeroInt.option_from(1 - n))
            n + 1
        end)
    end
    early = fn x: Int ->
        if x > 0 then return x * 2
        Iter.loop(0, fn n ->
            io.print(1 / must NonZeroInt.option_from(n))
            n
        end)
    end
    io.print(early(4))
    f: (String) -> Unit = drop
    _ = f
    io.print(spin(2))
end
`, "line 6: `NonZeroInt.option_from(n - limit)` found nothing", "8\nspin 0\nspin 1\nspin 2\n")
}

func TestIRLoopEndless_TestBodies(t *testing.T) {
	// A case ending in the loop, one ending in a binding of it, and one
	// running it in a `case` arm: each fails at its trap after the output
	// before it, and nothing after the loop runs.
	path := filepath.Join(t.TempDir(), "endless_test.nomi")
	src := `import std::io

test "a worker loop"
    assert 1 == 1
    Iter.loop(0, fn n ->
        io.print("worker ${n}")
        if n < 2 then return n + 1
        io.print(10 / must NonZeroInt.option_from(2 - n))
        n
    end)
end

test "a bound loop"
    assert 2 == 2
    _x = Iter.loop(fn ->
        io.print("bound")
        io.print(1 / must NonZeroInt.option_from(1 - 1))
    end)
end

test "a loop in an arm"
    assert 3 == 3
    case 1
        1 -> Iter.loop(fn ->
            io.print("arm")
            io.print(1 / must NonZeroInt.option_from(1 - 1))
        end)
        _ -> io.print("other")
    end
    io.print("never")
end
`
	if err := os.WriteFile(path, []byte(src), 0600); err != nil {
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
	var module *ir.Module
	for _, m := range res.IR {
		if m.Name() == path {
			module = m
		}
	}
	if module == nil || len(module.Tests()) != 3 {
		t.Fatalf("not every case was retained (declines: %v)", declined)
	}
	var out bytes.Buffer
	exit, reason := vm.NewProgram(module, res.IRModules(), &out).RunTests(path)
	if reason != "" {
		t.Fatalf("the VM could not run the cases: %s", reason)
	}
	report := out.String()
	if exit == 0 || strings.Contains(report, "never") || strings.Contains(report, "other") {
		t.Fatalf("exit %d, report:\n%s", exit, report)
	}
	for _, want := range []string{
		"  worker 0\n  worker 1\n  worker 2\n", "line 8: `NonZeroInt.option_from(2 - n)` found nothing",
		"  bound\n", "line 17: `NonZeroInt.option_from(1 - 1)` found nothing",
		"  arm\n", "line 26: `NonZeroInt.option_from(1 - 1)` found nothing",
	} {
		if !strings.Contains(report, want) {
			t.Errorf("the report lacks %q:\n%s", want, report)
		}
	}
}
