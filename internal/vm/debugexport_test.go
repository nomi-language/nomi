package vm_test

// THE DEBUGGER'S SCRIPTS, for an engine that debugs the same images.
//
// TestDebug_Export runs a script of debugger actions over each program of
// exportedDebugs on this VM, and writes under the directory NOMI_EXPORT_DEBUG
// names, for each: the program (`source`), its image (`image`), the script
// (`script`) and what a client saw (`seen`). rust/nomi-vm/tests/debugging.rs
// runs the same scripts on the Rust engine and compares:
//
//	NOMI_EXPORT_DEBUG=<an empty directory> go test ./internal/vm -run '^TestDebug_Export$' -count=1
//
// A script's first line is `run` for main or `test` for the test cases, and
// each other line is one action (debugScript.do). A stop writes why and where
// the program stopped, the stack of the thread that did, and the names of each
// of its frames with their parts. Go gives tasks no order, so a script with
// tasks stops only where the order they ran in does not show.

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/internal/expectation"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/vm"
	"github.com/nomi-language/nomi/rt"
	"github.com/nomi-language/nomi/std"
	"github.com/nomi-language/nomi/vmhost"
)

// exportedInput is every script's standard input.
const exportedInput = "alpha\nbeta\n"

type exportedDebug struct {
	name, source, script string
}

const stagesSrc = `import std::io

struct Countdown
    from: Int
end

impl Iter for Countdown
    fn each_while?(c: Countdown, yield: (Int) -> Bool) -> Bool
        n = c.from
        case
            n <= 0   -> True
            yield(n) -> each_while?(Countdown{from: n - 1}, yield)
            _        -> False
        end
    end
end

fn main()
    evens = Countdown{from: 5}
        |> Iter.filter(fn n ->
            r = Int.remainder(n, 2)
            r == 0
        end)
        |> Iter.map(fn n ->
            m = n * 10
            m
        end)
        |> Iter.to_list()
    total = Iter.reduce(evens, 0, fn sum, n ->
        s = sum + n
        s
    end)
    io.print("${evens} ${total}")
end
`

const closureSrc = `import std::io

fn adder(by: Int) -> (Int) -> Int
    twice = by * 2
    fn n ->
        sum = n + twice
        sum + by
    end
end

fn apply(f: (Int) -> Int, to: Int) -> Int
    first = f(to)
    f(first)
end

fn main()
    add = adder(3)
    r = apply(add, 1)
    fn fact(n: Int) -> Int
        if n <= 1 then
            1
        else
            rest = fact(n - 1)
            n * rest
        end
    end
    io.print("${r} ${fact(3)}")
end
`

const valuesSrc = `import
    std::io
    std::duration.Duration
end

struct Point
    x: Int
    y: Int
end

enum Shape
    Dot
    Circle(Float)
    Rect{w: Int, h: Int}
end

type UserId Int end

type Pair (Int, String) end

fn main()
    text = "a \"b\"\n"
    letter = "é"
    price = 12.50d
    ratio = 0.1 + 0.2
    flag = True
    unit = Unit
    point = Point{x: 1, y: 2}
    shapes = [Shape.Dot, .Circle(1.5), .Rect{w: 3, h: 4}]
    id = UserId(7)
    pair = Pair(1, "x")
    tuple = (1, ("in", 2.0), [3])
    anon = {name: "n", at: point}
    names = {"one" => 1, "two" => 2}
    grid = {(0, 1) => "a", (1, 0) => "b"}
    seen = Set[3, 1, 2]
    items = Vector[1, 2]
    some = Some(Some(point))
    fails: Result<Int, String> = Err("no")
    big = Iter.to_list(0..300)
    deep = Iter.to_list(Iter.map(0..30, fn n -> [n, n]))
    range = 1..10
    lazy = Iter.map(big, fn n -> n + 1)
    double = fn n: Int -> n * 2
    took = Duration.seconds(2)
    io.print("done")
    _ = (text, letter, price, ratio, flag, unit, point, shapes, id, pair, tuple, anon)
    _ = (names, grid, seen, items, some, fails, big, deep, range, lazy, double, took)
end
`

const scopesSrc = `import std::io

fn pick(n: Int) -> String
    label = case n
        0 -> "zero"
        k when k > 10 ->
            big = k * 2
            "big ${big}"
        k ->
            small = k + 1
            "small ${small}"
    end
    label = "${label}!"
    label
end

fn main()
    a = pick(0)
    b = pick(11)
    c = pick(3)
    io.print("${a}${b}${c}")
end
`

const cleanupSrc = `import std::io

fn close(name: String)
    io.print("closing ${name}")
end

fn open(n: Int) -> Result<Int, String>
    if n > 1 then Err("too big") else Ok(n)
end

fn both(n: Int) -> Result<Int, String>
    a = try open(n)
    defer close("a")
    b = try open(n + 1)
    defer close("b")
    Ok(a + b)
end

fn main()
    x = both(0)
    y = both(1)
    io.print("${x} ${y}")
end
`

const actorSrc = `import
    std::actors.Actor
    std::io
end

fn added(total: Int, n: Int) -> Int
    next = total + n
    next
end

fn main()
    result = concurrent scope
        counter = Actor.new(scope, 10)
        must Actor.update(counter, fn total -> added(total, 5))
        must Actor.get(counter, fn total ->
            shown = total * 2
            shown
        end)
    end
    io.print("${result}")
end
`

const testFileSrc = `fn half(n: Int) -> Int
    h = n / 2
    h
end

test "halves"
    subtests [(4, 2), (6, 4)], (n, want), "half of ${n}"
        got = half(n)
        assert got == want
    end
end

test "one more"
    got = half(8)
    assert got == 4
    refute got == 4
end

test "the last"
    assert half(2) == 1
end
`

const todoSrc = `import std::io

fn later(n: Int) -> Int
    if n > 0 then todo "not yet" else n
end

fn main()
    xs = Iter.map([0, 1], fn n -> later(n))
    io.print("${Iter.to_list(xs)}")
end
`

const mainDeferSrc = `import std::io

fn main() -> Result<Unit, String>
    defer io.print("cleaned")
    n = 1
    got = try fail(n)
    io.print("${got}")
    Ok(Unit)
end

fn fail(n: Int) -> Result<Int, String>
    Err("n is ${n}")
end
`

// Each value is changed at its last use, where an engine may change it in
// place.
const updateSrc = `import std::io

struct Store
    name: String
    items: Map<Int, Int>
end

fn stored(store: Store, key: Int) -> Store
    next = {..store, items: Map.put(store.items, key, 1)}
    next
end

fn put(items: Map<Int, Int>, key: Int) -> Map<Int, Int>
    next = Map.put(items, key, 1)
    next
end

fn main()
    few: Map<Int, Int> = {1 => 1}
    some = Vector[1, 2]
    more = put(put(few, 2), 3)
    store = stored(stored(Store{name: "s", items: more}, 4), 5)
    pushed = Vector.push(some, 3)
    many = Iter.reduce(1..=150, few, fn acc, i -> Map.put(acc, i, i))
    size = Map.size(put(many, 0))
    io.print("${store.items} ${pushed} ${size}")
end
`

// Calls whose arguments are changed, and one with a deferred call.
const againSrc = `import std::io

fn grown(items: Vector<Int>, by: Int) -> Vector<Int>
    more = Vector.push(items, by)
    by = by + 1
    Vector.push(more, by)
end

fn guarded(n: Int) -> Int
    defer io.print("left ${n}")
    small = part(n)
    small
end

fn part(n: Int) -> Int
    half = n / 2
    half
end

fn main()
    grew = grown(grown(Vector[0], 1), 5)
    mapped = Iter.to_list(Iter.map([1, 2], fn n -> part(n)))
    kept = guarded(8)
    io.print("${grew} ${mapped} ${kept}")
end
`

const capturedSrc = `import std::io

fn ask(question: String) -> String
    io.write("${question}? ")
    answer = io.read_line() |> Result.with_default(None) |> Option.with_default("")
    io.print("so ${answer}")
    answer
end

fn main()
    inner = fn ->
        io.eprint("careful")
        first = ask("name")
        nested = io.capture("x\ny", fn ->
            io.write("in")
            ask("deep")
        end)
        io.write(nested.output)
        ask("${first} age")
    end
    replayed = io.replay("name?\n    > Ada\nso Ada\nindeep? so x\nAda ag", inner)
    io.print(replayed.unread)
end
`

const pipesSrc = `import std::io

fn main()
    total = [3, 1, 2]
        |> Iter.map(fn n -> n * 2)
        |> Iter.filter(fn n -> n > 2)
        |> Iter.to_list()
        |> Iter.sort()
    many = 1..=150
        |> Iter.map(fn n -> n + 1)
        |> Iter.sum()
    unused = [1] |> Iter.map(fn n -> n)
    last = Iter.count(unused)
    io.print("${total} ${many} ${last}")
end
`

const intoSrc = `import std::io

fn twice(n: Int) -> Int
    n * 2
end

fn both(f: (Int) -> Int, n: Int) -> Int
    done = f(n) + twice(n)
    done
end

fn main()
    f = fn k: Int -> k + 1
    y = f(2) + Option.with_default(Option.map(Some(1), fn x -> x + 1), 0)
    z = twice(twice(y)) + both(twice, 3)
    a = both(fn n -> n - 1, both(f, 1))
    s = Iter.sum(Iter.map([1, 2], twice))
    e = y > 100 and twice(1) > 0
    b = if e then 1 else twice(y)
    io.print("${y} ${z} ${a} ${s} ${b}")
end
`

// Going back over effects that a second run would not repeat, and over what
// the program holds itself.
const backSrc = `import
    std::fs
    std::instant.Instant
    std::io
end

fn twice(n: Int) -> Int
    m = n * 2
    m
end

fn main()
    started = Instant.as_nanos(Instant.now()) > 0
    line = Result.with_default(io.read_line(), None) |> Option.with_default("none")
    x = twice(3)
    io.print("${line} ${x}")
    io.Writer.write_text(io.stdout, "written\n") |> Result.with_default(Unit)
    held = io.Reader.from_text("one\ntwo\n")
    first = io.Reader.read_line(held)
    second = io.Reader.read_line(held)
    found = fs.exists("no-such-file")
    captured = io.capture("in", fn ->
        got = io.read_line()
        io.print("got ${got}")
        got
    end)
    next = Result.with_default(io.read_line(), None) |> Option.with_default("none")
    same = started
    io.print("${next} ${first} ${second} ${found} ${captured.output}")
    io.print("last ${same}")
end
`

const sumSrc = `import std::io

fn add(acc: Int, n: Int) -> Int
    s = acc + n
    s
end

fn main()
    a = add(0, 1)
    b = add(a, 2)
    c = add(b, 3)
    io.print("${c}")
end
`

const backFaultSrc = `import std::io

fn half(n: Int) -> Int
    if n == 0 then todo "no half" else n / 2
end

fn main()
    io.print("one")
    a = half(8)
    b = half(a - 4)
    io.print("${b}")
end
`

var exportedDebugs = []exportedDebug{
	{"step", stepSrc, "run\nbreak 9\ngo\nover\nin\nover\nout\ncontinue"},
	{"landing", stepSrc, "run\nbreak 7 2 5 99\ngo\ncontinue\ncontinue\ncontinue"},
	{"out-of-main", stepSrc, "run\nbreak 5\ngo\nout\nout"},
	{"callback", lambdaSrc, "run\nbreak 8\ngo\nover\ncontinue\nbreak\nover\nover\nover\nfinish"},
	{"over-a-pipeline", lambdaSrc, "run\nbreak 6\ngo\nover\nover"},
	{"into-a-pipeline", lambdaSrc, "run\nbreak 6\ngo\nin\nin\nin\nin\nin\nin\nout\nin"},
	{"stages", stagesSrc, "run\nbreak 21 25 30\ngo\nout\nin\nover\nover\ncontinue\nbreak 9\ncontinue\nin\nin\nover\nbreak 30\ncontinue\nout\nfinish"},
	{"closures", closureSrc, "run\nbreak 6 24\ngo\nover\nover\nout\nin\nin\ncontinue\ncontinue\nout"},
	{"tail-calls", tailSrc, "run\nbreak 5\ngo\nout\nfinish"},
	{"over-tail-calls", tailSrc, "run\nbreak 12\ngo\nin\nover\nover\nover\nover\nover\nfinish"},
	{"one-line", oneLineSrc, "run\nbreak 4\ngo\ncontinue\ncontinue\ncontinue"},
	{"updates", updateSrc, "run\nbreak 10 15 25\ngo\ncontinue\ncontinue\nover\nover\ncontinue\ncontinue\nfinish"},
	{"shadowing", shadowSrc, "run\nbreak 5 8 10\ngo\ncontinue\ncontinue\ncontinue"},
	{"scopes", scopesSrc, "run\nbreak 8 9 11 13\ngo\ncontinue\ncontinue\ncontinue\ncontinue\nfinish"},
	{"boxes", boxedSrc, "run\nbreak 16\ngo\nin\nout\ncontinue"},
	{"values", valuesSrc, "run\nbreak 47\ngo\ncontinue"},
	{"fault", trapSrc, "run\ngo\ncontinue"},
	{"no-fault-stop", trapSrc, "run\nstops\ngo"},
	{"todo", todoSrc, "run\ngo\ncontinue"},
	{"main-error", mainErrSrc, "run\ngo\ncontinue"},
	{"main-error-deferred", mainDeferSrc, "run\nbreak 5\ngo\nover\nover\ncontinue"},
	{"cleanup", cleanupSrc, "run\nbreak 4 15\ngo\nover\nover\nover\nover\ncontinue\ncontinue"},
	{"assertion", assertSrc, "test\ngo\ncontinue"},
	{"test-file", testFileSrc, "test\nbreak 2 9\ngo\nout\nover\nover\ncontinue\ncontinue\nbreak\ncontinue\ncontinue"},
	{"functions", funcBreakSrc, "run\nfunctions Display.to_string|dbg.countdown|Option.map|countdwn|lambda|Card.to_string|Display.to_string for Card|Option.map<Int>|to_strin|\ngo\ncontinue\ncontinue\ncontinue\ncontinue\nfunctions countdown\ncontinue"},
	{"functions-and-lines", funcBreakSrc, "run\nbreak 14 15\nfunctions countdown\ngo\ncontinue\ncontinue\ncontinue\nfinish"},
	{"library", stdStepSrc, "run\nbreak 5\ngo\nin\nover\nover\nover"},
	{"past-the-library", stdStepSrc, "run\nskip\nbreak 5\ngo\nin\nover\nover\nin"},
	{"task", taskSrc, "run\nbreak 5\ngo\nover\nfinish"},
	{"tasks", twoTasksSrc, "run\nbreak 15\ngo\nover"},
	{"task-fault", taskTrapSrc, "run\nstops faults tasks\ngo\ncontinue\ncontinue"},
	{"actor", actorSrc, "run\nbreak 7 16 20\ngo\nover\ncontinue\nover\nfinish"},
	{"restart", againSrc, "run\nbreak 6\ngo\nrestart 0\ncontinue\nrestart 1\ncontinue\ncontinue\nrestart 0\nfinish"},
	{"restart-in-a-callback", againSrc, "run\nbreak 17\ngo\nrestart 0\ncontinue\nrestart 1\nrestart 2\nfinish"},
	{"restart-deferred", againSrc, "run\nbreak 12\ngo\nrestart 0\nrestart 1\nbreak 17\nrestart 0\nfinish"},
	{"restart-tail-calls", tailSrc, "run\nbreak 5\ngo\nrestart 0\nrestart 1\nfinish"},
	{"restart-fault", trapSrc, "run\ngo\nrestart 0\ncontinue\nfinish"},
	{"restart-main-error", mainErrSrc, "run\ngo\nrestart 0\ncontinue"},
	{"captured", capturedSrc, "run\nbreak 6 7 12 20\ngo\ncaptured 0\ncontinue\ncaptured 0\ncaptured 1\ncontinue\ncaptured 0\ncaptured 2\ncaptured 3\ncaptured 4\ncontinue\ncaptured 0\ncontinue\ncaptured 0\ncaptured 1\ncontinue\ncontinue\ncaptured 0\nfinish"},
	{"pipeline", pipesSrc, "run\nbreak 4 5 6 9 10 12 13 14\ngo\npipeline 0\ncontinue\npipeline 0\ncontinue\npipeline 0\ncontinue\npipeline 0\npipeline 2\nbreak 9 12 13 14\ncontinue\npipeline 0\ncontinue\npipeline 0\ncontinue\npipeline 0\ncontinue\npipeline 0\nfinish"},
	{"pipeline-of-a-user", stagesSrc, "run\nbreak 25 32 35\ngo\nfinish"},
	{"targets", intoSrc, "run\nskip\nbreak 14 15 16 17 18\ngo\ntargets\ninto 1\ntargets\ncontinue\ntargets\ninto 1\ncontinue\ntargets\ninto 2\ncontinue\ncontinue\ntargets\ninto 0\ncontinue\ntargets\ninto 0\ntargets\nfinish"},
	{"targets-in-the-library", intoSrc, "run\nbreak 14\ngo\ntargets\ninto 1\nfinish"},
	{"back", backSrc, "run\nskip\nbreak 30\ngo\nback\nback\nback\nback\nback\nback\nback\nback\nback\nback\nbreak 23 8\ncontinue\nreverse\nback\nback\nover\ncontinue\nin\ncontinue\nback\nout\nbreak 23 30\ncontinue\nreverse\nback\nbreak 30\ncontinue\ncontinue"},
	{"back-in-a-call", sumSrc, "run\nbreak 5\ngo\nback\nback\nin\nin\ncontinue\nback\nback\nback\nback\nback\nfinish"},
	{"reverse", sumSrc, "run\nbreak 5 12\ngo\ncontinue\ncontinue\ncontinue\nreverse\nreverse\nreverse\nreverse\nreverse\ncontinue\nbreak 4\ncontinue\nreverse\nbreak 12\ncontinue\nbreak 10\nfunctions add\nreverse\nreverse\nreverse\nfinish"},
	{"back-from-a-fault", backFaultSrc, "run\ngo\nback\nback\nback\nback\ncontinue\nreverse\ncontinue\ncontinue"},
	{"back-from-main-error", mainErrSrc, "run\ngo\nback\ncontinue\ncontinue"},
	{"back-over-a-pipeline", lambdaSrc, "run\nbreak 8\ngo\nback\nback\nbreak 8\ncontinue\ncontinue\nreverse\nfinish"},
	{"back-and-restart", sumSrc, "run\nbreak 5\ngo\nrestart 0\nover\nback\nback\nback\nin\ncontinue\ncontinue\nrestart 0\nback\nfinish"},
	{"back-in-a-test", testFileSrc, "test\nbreak 15 20\ngo\nback\nback\ncontinue\ncontinue\nback\ncontinue\nreverse\nfinish"},
	{"back-with-tasks", taskSrc, "run\nbreak 5\ngo\nback\nreverse\nfinish"},
}

// debugScript runs one script and writes what it sees.
type debugScript struct {
	*travelSession
	tests bool
	seen  strings.Builder
	// thread is the one that stopped last, or 0 when the program is over.
	thread int
}

// TestDebug_Export writes the scripts, the images and what this VM's
// debugger shows (the package's debugexport_test.go).
func TestDebug_Export(t *testing.T) {
	out := os.Getenv("NOMI_EXPORT_DEBUG")
	if out == "" {
		t.Skip("writes what the debugger's scripts see; set NOMI_EXPORT_DEBUG to an empty directory outside the repository")
	}
	root, err := expectation.Root()
	if err != nil {
		t.Fatal(err)
	}
	if _, inside := pathUnder(root, out); inside || !filepath.IsAbs(out) {
		t.Fatalf("NOMI_EXPORT_DEBUG=%s: name an absolute path outside the repository", out)
	}
	if entries, err := os.ReadDir(out); err == nil && len(entries) > 0 {
		t.Fatalf("NOMI_EXPORT_DEBUG=%s is not empty", out)
	}
	stops := 0
	for _, x := range exportedDebugs {
		t.Run(x.name, func(t *testing.T) {
			kind, actions, _ := strings.Cut(x.script, "\n")
			s := &debugScript{travelSession: travelProgram(t, x.source, exportedInput), tests: kind == "test"}
			for _, action := range strings.Split(actions, "\n") {
				s.do(action)
			}
			if s.thread != 0 {
				t.Fatalf("the script leaves the program stopped:\n%s", s.seen.String())
			}
			stops += strings.Count(s.seen.String(), "\nstopped: ")
			image := debugImage(t, x.source, s.tests)
			dir := filepath.Join(out, x.name)
			if err := os.MkdirAll(dir, 0o755); err != nil {
				t.Fatal(err)
			}
			for name, data := range map[string][]byte{
				"source": []byte(x.source), "image": image, "script": []byte(x.script + "\n"), "seen": []byte(s.seen.String()),
			} {
				if err := os.WriteFile(filepath.Join(dir, name), data, 0o644); err != nil {
					t.Fatal(err)
				}
			}
		})
	}
	t.Logf("%d scripts, %d stops: %s", len(exportedDebugs), stops, out)
}

func debugImage(t *testing.T, source string, tests bool) []byte {
	t.Helper()
	p, err := vmhost.LoadSource("dbg", source)
	if err != nil {
		t.Fatalf("load: %v", err)
	}
	var image []byte
	if tests {
		image, _, err = p.TestImage()
	} else {
		image, err = p.EngineImage()
	}
	if err != nil {
		t.Fatal(err)
	}
	return image
}

// do is one action of a script:
//
//	break <line>...        the file's breakpoints are these
//	functions <name>|...   the breakpoints of functions are these
//	stops <kind>...        stop for these failures: faults, assertions, main, tasks
//	skip                   steps do not end in the standard library
//	go                     start the program, up to its first stop
//	continue, in, over, out, back, reverse
//	finish                 nothing stops the program any more
//	threads                the threads that are live
//	restart <n>            frame n of the stack starts again
//	targets                the calls of the statement that a step can go into
//	into <n>               step into the nth of them
//	pipeline <n>           the stages of the pipeline that frame n is in
//	captured <n>           the captures that frame n is in
func (s *debugScript) do(line string) {
	s.t.Helper()
	action, rest, _ := strings.Cut(line, " ")
	args := strings.Fields(rest)
	fmt.Fprintf(&s.seen, "> %s\n", line)
	switch action {
	case "continue", "in", "over", "out", "finish", "back", "reverse", "restart", "targets", "into", "pipeline", "captured":
		if s.thread == 0 {
			s.t.Fatalf("the program is over:\n%s", s.seen.String())
		}
	}
	switch action {
	case "break":
		var lines []int
		for _, arg := range args {
			n, err := strconv.Atoi(arg)
			if err != nil {
				s.t.Fatal(err)
			}
			lines = append(lines, n)
		}
		for _, bp := range s.breakAt(lines...) {
			fmt.Fprintf(&s.seen, "breakpoint: %t %d\n", bp.Verified, bp.Resolved)
		}
	case "functions":
		var specs []vm.FunctionBreakpointSpec
		for _, name := range strings.Split(rest, "|") {
			specs = append(specs, vm.FunctionBreakpointSpec{Name: name})
		}
		for _, fb := range s.d.SetFunctionBreakpoints(specs) {
			fmt.Fprintf(&s.seen, "function: %q at %s, similar %q\n", fb.Functions, shownPos(fb.Pos), fb.Similar)
		}
	case "stops":
		var f vm.ExceptionFilters
		for _, arg := range args {
			switch arg {
			case "faults":
				f.Traps = true
			case "assertions":
				f.Assertions = true
			case "main":
				f.MainErrors = true
			case "tasks":
				f.TaskFailures = true
			}
		}
		s.d.SetExceptionFilters(f)
	case "skip":
		s.d.SetSkipFiles(std.IsSourcePath)
	case "go":
		if s.tests {
			s.testPasses()
		} else {
			s.runPasses()
		}
		s.next()
	case "back", "reverse":
		back := s.d.StepBack
		if action == "reverse" {
			back = s.d.ReverseContinue
		}
		if err := back(s.thread); err != nil {
			fmt.Fprintf(&s.seen, "refused: %v\n", err)
			return
		}
		s.next()
	case "continue":
		s.d.Continue()
		s.next()
	case "in":
		s.d.StepIn(s.thread)
		s.next()
	case "over":
		s.d.StepOver(s.thread)
		s.next()
	case "out":
		s.d.StepOut(s.thread)
		s.next()
	case "restart":
		if name, err := s.d.RestartFrame(s.frame(rest)); err != nil {
			fmt.Fprintf(&s.seen, "refused: %v\n", err)
		} else {
			fmt.Fprintf(&s.seen, "restarted: %s\n", name)
			s.next()
		}
	case "targets":
		for _, target := range s.targets() {
			fmt.Fprintf(&s.seen, "target: %s at %s\n", target.Label, shownPos(target.Pos))
		}
	case "into":
		targets, n := s.targets(), s.number(rest)
		if n >= len(targets) {
			s.t.Fatalf("no target %d:\n%s", n, s.seen.String())
		}
		if err := s.d.StepInto(s.thread, targets[n].ID); err != nil {
			s.t.Fatal(err)
		}
		s.next()
	case "pipeline":
		stages, err := s.d.Pipeline(s.frame(rest))
		if err != nil {
			s.t.Fatal(err)
		}
		for _, stage := range stages {
			s.variable(stage)
		}
	case "captured":
		captured, err := s.d.Captured(s.frame(rest))
		if err != nil {
			s.t.Fatal(err)
		}
		for _, c := range captured {
			fmt.Fprintf(&s.seen, "captured: %s at %s: %q %q %q\n", c.Label, shownPos(c.Site), c.Output, c.Errors, c.Transcript)
			if c.Replay {
				fmt.Fprintf(&s.seen, "  read %q, to come %q, %s\n", c.Read, c.Unread, c.Diverged)
			}
		}
	case "threads":
		for _, th := range s.d.Threads() {
			fmt.Fprintf(&s.seen, "thread: %s\n", th.Name)
		}
	case "finish":
		s.breakAt()
		s.d.SetFunctionBreakpoints(nil)
		s.d.SetExceptionFilters(vm.ExceptionFilters{})
		s.d.Continue()
		s.next()
	default:
		s.t.Fatalf("no action %q", line)
	}
}

// testPasses is runPasses for the program's test cases.
func (s *debugScript) testPasses() {
	go func() {
		for {
			pass := s.d.StartPass()
			failed := false
			for _, c := range s.p.Cases(pass.Gate(s.shown), vmhost.TestOptions{}) {
				failed = failed || c.Err != nil || c.Blocked != nil
			}
			if pass.Abandoned() && s.d.Planned() {
				continue
			}
			if failed {
				s.done <- errors.New("a test failed")
			} else {
				s.done <- nil
			}
			return
		}
	}()
}

func (s *debugScript) number(text string) int {
	s.t.Helper()
	n, err := strconv.Atoi(text)
	if err != nil {
		s.t.Fatal(err)
	}
	return n
}

// frame is a frame of the thread that stopped last.
func (s *debugScript) frame(at string) int {
	s.t.Helper()
	frames, err := s.d.Stack(s.thread)
	if err != nil {
		s.t.Fatal(err)
	}
	n := s.number(at)
	if n >= len(frames) {
		s.t.Fatalf("no frame %d:\n%s", n, s.seen.String())
	}
	return frames[n].ID
}

func (s *debugScript) targets() []vm.StepTarget {
	s.t.Helper()
	targets, err := s.d.StepInTargets(s.frame("0"))
	if err != nil {
		s.t.Fatal(err)
	}
	return targets
}

// next waits for the next stop, or the end, and writes it.
func (s *debugScript) next() {
	s.t.Helper()
	select {
	case st := <-s.d.Events():
		s.thread = st.Thread
		s.show(st)
	case err := <-s.done:
		if s.thread = 0; s.tests {
			fmt.Fprintf(&s.seen, "ended: failed %t\n", err != nil)
			return
		}
		fmt.Fprintf(&s.seen, "ended: failed %t\n%s", err != nil, s.shown.String())
	case <-time.After(10 * time.Second):
		s.t.Fatalf("no stop within 10s:\n%s", s.seen.String())
	}
}

func (s *debugScript) show(st vm.Stop) {
	s.t.Helper()
	fmt.Fprintf(&s.seen, "stopped: %s at %s, line %t, functions %v\n", st.Reason, shownPos(st.Pos),
		st.Reason == vm.StopBreakpoint && !st.NotLines, st.Functions)
	if st.Text != "" {
		fmt.Fprintf(&s.seen, "text: %s\n", st.Text)
	}
	frames, err := s.d.Stack(st.Thread)
	if err != nil {
		s.t.Fatal(err)
	}
	for _, f := range frames {
		native, replaced := f.Via, ""
		if f.Tail {
			replaced = " tail"
		}
		if native {
			replaced = " native"
		}
		fmt.Fprintf(&s.seen, "frame: %s %s%s\n", f.Name, shownPos(f.Pos), replaced)
		if native {
			continue
		}
		vars, err := s.d.Locals(f.ID)
		if err != nil {
			s.t.Fatal(err)
		}
		for _, v := range vars {
			s.variable(v)
		}
	}
}

func (s *debugScript) variable(v vm.Variable) {
	text := v.Text
	if text == "" {
		text = v.Value.Text()
	}
	fmt.Fprintf(&s.seen, "  %s: %s = (%s) %s, bound at %s\n", v.Name, v.Type, v.Value.Type(), text, shownPos(v.Decl))
	s.parts(v.Value, 2)
}

// parts writes the first parts of a value, and theirs.
func (s *debugScript) parts(v rt.Inspected, depth int) {
	for _, c := range v.Children(0, 4) {
		fmt.Fprintf(&s.seen, "%s%s = (%s) %s, %d parts\n", strings.Repeat("  ", depth), c.Name,
			c.Value.Type(), c.Value.Text(), c.Value.NumChildren())
		if depth < 5 {
			s.parts(c.Value, depth+1)
		}
	}
}

func shownPos(p ir.Pos) string {
	if !p.IsValid() {
		return "none"
	}
	return fmt.Sprintf("%s:%d:%d", filepath.Base(p.File()), p.Line(), p.Col())
}
