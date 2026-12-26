package vmhost_test

import (
	"bytes"
	"context"
	"os"
	"regexp"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/vmhost"
)

// infiniteIterCase is one pipeline the agreement test runs both ways. expr
// writes it with each of its sources passed through src: as written, for
// the checker, and through `hide`, which the checker does not follow, for
// the runtime.
type infiniteIterCase struct {
	name string
	// fns names the std functions the case exercises, for the coverage
	// check.
	fns  []string
	expr func(src func(string) string) string
	// infinite is whether the runtime traps on it: a case that does not
	// say what it expects proves nothing.
	infinite bool
}

func pipe(source, rest string) func(func(string) string) string {
	return func(src func(string) string) string { return src(source) + rest }
}

// infiniteIterCases holds a case for every std function the checker's
// tables name and every function `impl Iter` declares in std/iter.nomi.
var infiniteIterCases = []infiniteIterCase{
	// Sources.
	{"repeat", []string{"Iter.repeat"}, pipe("Iter.repeat(1)", " |> Iter.to_list()"), true},
	{"from", []string{"Iter.from"}, pipe("Iter.from(0)", " |> Iter.to_list()"), true},
	{"iterate", []string{"Iter.iterate"}, pipe("Iter.iterate(1, fn x -> x + 1)", " |> Iter.to_list()"), true},
	{"iterate that can break", []string{"Iter.iterate"}, pipe("Iter.iterate(0, fn n ->\n        if n > 2 then\n            break n\n        else\n            n + 1\n        end\n    end)", " |> Iter.to_list()"), false},
	{"Range.from", []string{"Range.from"}, pipe("Range.from(1)", " |> Iter.to_list()"), true},
	{"Range.from at the bound", []string{"Range.from"}, pipe("Range.from(9_223_090_561_878_065_151)", " |> Iter.to_list()"), true},
	{"Range.from near 2^63", []string{"Range.from"}, pipe("Range.from(9_223_372_036_854_775_800)", " |> Iter.to_list()"), true},
	{"Range.from past 2^63", []string{"Range.from"}, pipe("Range.from(100_000_000_000_000_000_000)", " |> Iter.to_list()"), true},
	{"Range.from a negative start", []string{"Range.from"}, pipe("Range.from(-1)", " |> Iter.to_list()"), true},
	{"Range.from the least Int", []string{"Range.from"}, pipe("Range.from(-9_223_372_036_854_775_807)", " |> Iter.count()"), true},
	{"Range.naturals", []string{"Range.naturals"}, pipe("Range.naturals()", " |> Iter.count()"), true},
	{"Range.step_by", []string{"Range.step_by"}, pipe("Range.from(1) |> Range.step_by(2)", " |> Iter.to_list()"), true},
	{"Range.step_by down", []string{"Range.step_by"}, pipe("Range.naturals() |> Range.step_by(-3)", " |> Iter.to_list()"), true},
	{"Range.step_by down from a negative start", []string{"Range.step_by"}, pipe("Range.from(-5) |> Range.step_by(-2)", " |> Iter.to_list()"), true},
	{"Range.step_by up from a negative start", []string{"Range.step_by"}, pipe("Range.from(-5) |> Range.step_by(2)", " |> Iter.to_list()"), true},
	{"Range.step_by down near -2^63", []string{"Range.step_by"}, pipe("Range.from(-9_223_372_036_854_775_000) |> Range.step_by(-1)", " |> Iter.count()"), true},
	{"Range.step_by that does not move", []string{"Range.step_by"}, pipe("Range.from(1) |> Range.step_by(0)", " |> Iter.to_list()"), false},
	// Adapters, each between a hidden infinite source and a terminal.
	{"map", []string{"Iter.map"}, pipe("Iter.from(0)", " |> Iter.map(fn x -> x * 2) |> Iter.to_list()"), true},
	{"map that can break", []string{"Iter.map"}, pipe("Iter.from(0)", " |> Iter.map(fn x ->\n        if x > 2 then\n            break x\n        else\n            x\n        end\n    end) |> Iter.to_list()"), false},
	{"filter", []string{"Iter.filter"}, pipe("Iter.from(0)", " |> Iter.filter(fn x -> x > 3) |> Iter.to_list()"), true},
	{"reject", []string{"Iter.reject"}, pipe("Iter.from(0)", " |> Iter.reject(fn x -> x > 3) |> Iter.to_list()"), true},
	{"filter_map", []string{"Iter.filter_map"}, pipe("Iter.from(0)", " |> Iter.filter_map(fn x -> if x > 3 then Some(x) else None) |> Iter.to_list()"), true},
	{"filter that can break", []string{"Iter.filter"}, pipe("Iter.from(0)", " |> Iter.filter(fn x ->\n        if x > 2 then\n            break False\n        else\n            True\n        end\n    end) |> Iter.to_list()"), false},
	{"drop", []string{"Iter.drop"}, pipe("Iter.from(0)", " |> Iter.drop(2) |> Iter.to_list()"), true},
	{"drop_while", []string{"Iter.drop_while"}, pipe("Iter.from(0)", " |> Iter.drop_while(fn x -> x < 10) |> Iter.to_list()"), true},
	{"with_index", []string{"Iter.with_index"}, pipe("Iter.from(0)", " |> Iter.with_index() |> Iter.to_list()"), true},
	{"intersperse", []string{"Iter.intersperse"}, pipe("Iter.from(0)", " |> Iter.intersperse(-1) |> Iter.to_list()"), true},
	{"scan", []string{"Iter.scan"}, pipe("Iter.from(0)", " |> Iter.scan(0, fn total, x -> total + x) |> Iter.to_list()"), true},
	{"chunk_by", []string{"Iter.chunk_by"}, pipe("Iter.from(0)", " |> Iter.chunk_by(fn x -> x / 4) |> Iter.to_list()"), true},
	{"chunk_equal", []string{"Iter.chunk_equal"}, pipe("Iter.repeat(1)", " |> Iter.chunk_equal() |> Iter.to_list()"), true},
	{"flat_map", []string{"Iter.flat_map"}, pipe("Iter.from(0)", " |> Iter.flat_map(fn x -> [x, x]) |> Iter.to_list()"), true},
	{"flatten", []string{"Iter.flatten"}, pipe("Iter.repeat([1])", " |> Iter.flatten() |> Iter.to_list()"), true},
	{"Option.values", []string{"Option.values"}, pipe("Iter.repeat(Option.Some(1))", " |> Option.values() |> Iter.to_list()"), true},
	{"chunks", []string{"Iter.chunks"}, pipe("Iter.from(0)", " |> Iter.chunks(3) |> Iter.to_list()"), true},

	{"windows", []string{"Iter.windows"}, pipe("Iter.from(0)", " |> Iter.windows(2) |> Iter.to_list()"), true},
	{"Task.map", []string{"Task.map"}, pipe("Iter.repeat(1)", " |> Task.map(fn x -> x * 2, max_running: 2) |> Iter.to_list()"), true},

	{"cycle of an infinite source", []string{"Iter.cycle"}, pipe("Iter.from(0)", " |> Iter.cycle() |> Iter.to_list()"), true},
	{"cycle of a list", []string{"Iter.cycle"}, pipe("[1, 2] |> Iter.cycle()", " |> Iter.to_list()"), true},
	{"cycle of a vector", []string{"Iter.cycle"}, pipe("Vector[1] |> Iter.cycle()", " |> Iter.to_list()"), true},
	{"cycle of a set", []string{"Iter.cycle"}, pipe("Set[1] |> Iter.cycle()", " |> Iter.to_list()"), true},
	{"cycle of a map", []string{"Iter.cycle"}, pipe("{1 => 2} |> Iter.cycle()", " |> Iter.to_list()"), true},
	{"cycle of an empty list", []string{"Iter.cycle"}, pipe("Iter.take([1], 0) |> Iter.to_list() |> Iter.cycle()", " |> Iter.to_list()"), false},
	{"concat", []string{"Iter.concat"}, func(src func(string) string) string {
		return "Iter.concat([1], " + src("Iter.from(0)") + ") |> Iter.to_list()"
	}, true},
	{"concat of two finite", []string{"Iter.concat"}, pipe("Iter.concat([1], [2])", " |> Iter.to_list()"), false},
	{"zip of two", []string{"Iter.zip"}, func(src func(string) string) string {
		return "Iter.zip(" + src("Iter.from(0)") + ", " + src("Iter.repeat(\"a\")") + ") |> Iter.to_list()"
	}, true},
	{"zip with a finite side", []string{"Iter.zip"}, func(src func(string) string) string {
		return "Iter.zip(" + src("Iter.from(0)") + ", [\"a\"]) |> Iter.to_list()"
	}, false},
	{"take", []string{"Iter.take"}, pipe("Iter.from(0)", " |> Iter.take(3) |> Iter.to_list()"), false},
	{"take_while", []string{"Iter.take_while"}, pipe("Iter.from(0)", " |> Iter.take_while(fn x -> x < 3) |> Iter.to_list()"), false},
	// A reader's lines and chunks end with the stream, though each is
	// built over an endless `Iter.repeat`.
	{"Reader.lines", []string{"Reader.lines"}, pipe(`Reader.lines(Reader.from_text("a\nb"))`, " |> Iter.to_list()"), false},
	{"Reader.chunks", []string{"Reader.chunks"}, pipe(`Reader.chunks(Reader.from_text("abc"), size: 2)`, " |> Iter.count()"), false},
	// Terminals that must reach the end.
	{"to_list", []string{"Iter.to_list"}, pipe("Iter.repeat(1)", " |> Iter.to_list()"), true},
	{"to_vector", []string{"Iter.to_vector"}, pipe("Iter.from(0)", " |> Iter.to_vector()"), true},
	{"to_set", []string{"Iter.to_set"}, pipe("Iter.from(0)", " |> Iter.to_set()"), true},
	{"to_map", []string{"Iter.to_map"}, pipe("Iter.from(0) |> Iter.map(fn x -> (x, x))", " |> Iter.to_map()"), true},
	{"count", []string{"Iter.count"}, pipe("Iter.repeat(1)", " |> Iter.count()"), true},
	{"count_by", []string{"Iter.count_by"}, pipe("Iter.from(0)", " |> Iter.count_by(fn x -> x > 3)"), true},
	{"last", []string{"Iter.last"}, pipe("Iter.from(0)", " |> Iter.last()"), true},
	{"reverse", []string{"Iter.reverse"}, pipe("Iter.from(0)", " |> Iter.reverse()"), true},
	{"transpose", []string{"Iter.transpose"}, pipe("Iter.repeat([1])", " |> Iter.transpose()"), true},
	{"permutations", []string{"Iter.permutations"}, pipe("Iter.from(0)", " |> Iter.permutations()"), true},
	{"combinations", []string{"Iter.combinations"}, pipe("Iter.from(0)", " |> Iter.combinations(2)"), true},
	{"sort", []string{"Iter.sort"}, pipe("Iter.from(0)", " |> Iter.sort()"), true},
	{"sort_by", []string{"Iter.sort_by"}, pipe("Iter.from(0)", " |> Iter.sort_by(fn x -> 0 - x)"), true},
	{"sort_with", []string{"Iter.sort_with"}, pipe("Iter.from(0)", " |> Iter.sort_with(Int.compare)"), true},
	{"partition", []string{"Iter.partition"}, pipe("Iter.from(0)", " |> Iter.partition(fn x -> x > 1)"), true},
	{"group_by", []string{"Iter.group_by"}, pipe("Iter.from(0)", " |> Iter.group_by(fn x -> Int.remainder(x, 2))"), true},
	{"frequencies", []string{"Iter.frequencies"}, pipe("Iter.from(0)", " |> Iter.frequencies()"), true},
	{"min", []string{"Iter.min"}, pipe("Iter.from(0)", " |> Iter.min()"), true},
	{"max", []string{"Iter.max"}, pipe("Iter.repeat(1)", " |> Iter.max()"), true},
	{"min_by", []string{"Iter.min_by"}, pipe("Iter.repeat(1)", " |> Iter.min_by(fn x -> x)"), true},
	{"max_by", []string{"Iter.max_by"}, pipe("Iter.repeat(1)", " |> Iter.max_by(fn x -> x)"), true},
	{"sum", []string{"Iter.sum"}, pipe("Iter.from(0)", " |> Iter.sum()"), true},
	// Ones, so the product never overflows and only the endless source can end it.
	{"product", []string{"Iter.product"}, pipe("Iter.repeat(1)", " |> Iter.product()"), true},
	{"sum_by", []string{"Iter.sum_by"}, pipe("Iter.from(0)", " |> Iter.sum_by(fn x -> x + 1)"), true},
	{"product_by", []string{"Iter.product_by"}, pipe("Iter.repeat(0)", " |> Iter.product_by(fn x -> x + 1)"), true},
	{"mean", []string{"Iter.mean"}, pipe("Iter.from(0)", " |> Iter.mean()"), true},
	{"mean_by", []string{"Iter.mean_by"}, pipe("Iter.repeat(1.5)", " |> Iter.mean_by(fn x -> x * 2.0)"), true},
	{"reduce", []string{"Iter.reduce"}, pipe("Iter.repeat(1)", " |> Iter.reduce(0, fn total, x -> total + x)"), true},
	{"reduce that can break", []string{"Iter.reduce"}, pipe("Iter.from(0)", " |> Iter.reduce(0, fn total, x ->\n        if x > 4 then\n            break total\n        else\n            total + x\n        end\n    end)"), false},
	{"each", []string{"Iter.each"}, pipe("Iter.repeat(1)", " |> Iter.each(fn _x -> Unit)"), true},
	{"run", []string{"Iter.run"}, pipe("Iter.repeat(1)", " |> Iter.run()"), true},
	{"each that can break", []string{"Iter.each"}, pipe("Iter.from(0)", " |> Iter.each(fn x ->\n        if x > 4 then\n            break\n        else\n            Unit\n        end\n    end)"), false},
	{"map_reduce", []string{"Iter.map_reduce"}, pipe("Iter.from(0)", " |> Iter.map_reduce(0, fn s, x -> (s + x, x))"), true},
	{"String.join", []string{"String.join"}, pipe("Iter.repeat(\"a\")", " |> String.join(\", \")"), true},
	{"Result.partition", []string{"Result.partition"}, pipe("Iter.repeat(ok)", " |> Result.partition()"), true},
	{"Task.map_ok", []string{"Task.map_ok"}, func(src func(string) string) string {
		return "Task.map_ok(" + src("Iter.repeat(1)") + ", fn x -> if x > 0 then Ok(x) else Err(\"no\"), max_running: 2)"
	}, true},
	// Terminals that may stop early.
	{"find", []string{"Iter.find"}, pipe("Iter.from(0)", " |> Iter.find(fn x -> x > 3)"), false},
	{"reduce_ok", []string{"Iter.reduce_ok"}, pipe("Iter.from(0)", " |> Iter.reduce_ok(0, fn total, x -> if x > 4 then Err(total) else Ok(total + x))"), false},
	{"find_map", []string{"Iter.find_map"}, pipe("Iter.from(0)", " |> Iter.find_map(fn x -> if x > 3 then Some(x) else None)"), false},
	{"find_index", []string{"Iter.find_index"}, pipe("Iter.from(0)", " |> Iter.find_index(fn x -> x > 3)"), false},
	{"first", []string{"Iter.first"}, pipe("Iter.repeat(1)", " |> Iter.first()"), false},
	{"get", []string{"Iter.get"}, pipe("Iter.from(0)", " |> Iter.get(4)"), false},
	{"any_match?", []string{"Iter.any_match?"}, pipe("Iter.from(0)", " |> Iter.any_match?(fn x -> x == 7)"), false},
	{"all_match?", []string{"Iter.all_match?"}, pipe("Iter.from(0)", " |> Iter.all_match?(fn x -> x < 7)"), false},
	{"contains", []string{"Iter.contains?"}, pipe("Iter.from(0)", " |> Iter.contains?(1_000)"), false},
	{"empty?", []string{"Iter.empty?"}, pipe("Iter.from(0)", " |> Iter.empty?()"), false},
	{"each_while?", []string{"Iter.each_while?"}, pipe("Iter.from(0)", " |> Iter.each_while?(fn x -> x < 3)"), false},
	{"known_count", []string{"Iter.known_count"}, pipe("Iter.from(0)", " |> Iter.known_count()"), false},
	{"infinite?", []string{"Iter.infinite?"}, pipe("Iter.from(0)", " |> Iter.infinite?()"), false},
	{"Option.collect", []string{"Option.collect"}, pipe("Range.naturals() |> Iter.map(fn n -> if n < 3 then Option.Some(n) else Option.None)", " |> Option.collect()"), false},
	{"Result.collect", []string{"Result.collect"}, pipe("Iter.from(0) |> Iter.map(fn n -> if n < 3 then Result.Ok(n) else Result.Err(\"x\"))", " |> Result.collect()"), false},
}

// infiniteIterRuntimeNames is each case whose trap names a terminal other
// than the one the program called, and that name.
var infiniteIterRuntimeNames = map[string]string{}

// infiniteIterRuntimeSources is each case whose source the runtime cannot
// tell apart from another: the name its trap gives, and the name the
// checker gives. `Range.naturals()` is the value `Range.from(0)` builds, so
// the trap names `Range.from`; the checker sees the call and names
// `Range.naturals`. `Task.map`'s walk is an iterator std declares, so
// the trap names its type, `Spawned`; the checker names the source the
// walk keeps endless.
var infiniteIterRuntimeSources = map[string]struct{ runtime, checker string }{
	"Range.naturals": {"Range.from", "Range.naturals"},
	"Task.map":       {"Spawned", "Iter.repeat"},
}

// infiniteIterUntested names the std functions the agreement test does not
// run, with the reason.
var infiniteIterUntested = map[string]string{
	// `Iter.loop` takes no source.
	"Iter.loop": "takes no iterator",
}

// infiniteIterProgram is the program main of which binds expr.
func infiniteIterProgram(expr string) string {
	src := strings.Replace(infiniteIterMain, "EXPR", expr, 1)
	if strings.Contains(expr, "Task.") {
		src = "import std::tasks.Task\n\n" + src
	}
	if strings.Contains(expr, "Reader.") {
		src = "import std::io.Reader\n\n" + src
	}
	return src
}

const infiniteIterMain = `fn hide<T>(xs: Iter<T>) -> Iter<T>
    xs
end

fn main()
    ok: Result<Int, String> = Result.Ok(1)
    _ = ok
    _ = hide([1])
    _ = EXPR
end
`

// The checker reports an infinite iterator exactly where the runtime traps
// on one at once, with the runtime's words. Each case runs twice: as
// written, where the checker must reject it iff the case is infinite, and
// with its sources passed through a function, which the checker does not
// follow, where the runtime must trap iff the case is infinite. Every `impl
// Iter` function std/iter.nomi declares, and every name in the checker's
// tables, must have a case, so neither can grow alone.
func TestInfiniteIterCheckAgreesWithTheRuntime(t *testing.T) {
	t.Setenv("NOMI_COLOR", "never")
	covered := map[string]bool{}
	for _, c := range infiniteIterCases {
		for _, fn := range c.fns {
			covered[fn] = true
		}
	}
	terminals, adapters, sources := analysis.InfiniteIterTables()
	for _, fn := range slices.Concat(terminals, adapters, sources, stdIterFunctions(t)) {
		if !covered[fn] && infiniteIterUntested[fn] == "" {
			t.Errorf("no agreement case runs %s", fn)
		}
	}
	trapLine := regexp.MustCompile("`[^`]+` of an infinite iterator \\(`[^`]+`\\) never finishes; limit it with `Iter.take` or `Iter.take_while`")
	for _, c := range infiniteIterCases {
		t.Run(c.name, func(t *testing.T) {
			direct := infiniteIterProgram(c.expr(func(s string) string { return s }))
			_, err := vmhost.LoadSource("main.nomi", direct)
			var checked string
			if err != nil {
				checked = trapLine.FindString(err.Error())
				if checked == "" {
					t.Fatalf("the front end rejects this for another reason: %v\n%s", err, direct)
				}
			}
			hidden := infiniteIterProgram(c.expr(func(s string) string { return "hide(" + s + ")" }))
			p, err := vmhost.LoadSource("main.nomi", hidden)
			if err != nil {
				t.Fatalf("the front end rejects the hidden form: %v\n%s", err, hidden)
			}
			ctx, cancel := context.WithTimeout(context.Background(), 20*time.Second)
			defer cancel()
			var out bytes.Buffer
			runErr := p.Run(ctx, &out, nil, false)
			var trapped string
			if runErr != nil {
				trapped = trapLine.FindString(runErr.Error() + out.String())
				if trapped == "" {
					t.Fatalf("the hidden form fails for another reason: %v\n%s\n%s", runErr, out.String(), hidden)
				}
			} else if trapLine.MatchString(out.String()) {
				trapped = trapLine.FindString(out.String())
			}
			if (trapped != "") != c.infinite {
				t.Fatalf("the runtime traps: %q; the case says infinite = %v\n%s", trapped, c.infinite, hidden)
			}
			if runtimeName, ok := infiniteIterRuntimeNames[c.name]; ok {
				if !strings.HasPrefix(trapped, "`"+runtimeName+"` ") {
					t.Fatalf("the runtime now traps with %q, not naming `%s`; remove the case from infiniteIterRuntimeNames", trapped, runtimeName)
				}
				trapped = strings.Replace(trapped, "`"+runtimeName+"`", "`"+c.fns[0]+"`", 1)
			}
			if source, ok := infiniteIterRuntimeSources[c.name]; ok {
				if !strings.Contains(trapped, "(`"+source.runtime+"`)") {
					t.Fatalf("the runtime now traps with %q, not naming `%s`; remove the case from infiniteIterRuntimeSources", trapped, source.runtime)
				}
				trapped = strings.Replace(trapped, "(`"+source.runtime+"`)", "(`"+source.checker+"`)", 1)
			}
			if checked != trapped {
				t.Fatalf("the checker reports %q where the runtime traps with %q\n%s", checked, trapped, direct)
			}
		})
	}
}

// stdIterFunctions is "Iter.<name>" for every function std/iter.nomi's
// `impl Iter` blocks declare.
func stdIterFunctions(t *testing.T) []string {
	t.Helper()
	text, err := os.ReadFile("../std/iter.nomi")
	if err != nil {
		t.Fatal(err)
	}
	decl := regexp.MustCompile(`(?m)^    (?:pub (?:host )?|open )fn ([a-z_?]+)`)
	out := []string{"Iter.each_while?"}
	for _, m := range decl.FindAllStringSubmatch(string(text), -1) {
		out = append(out, "Iter."+m[1])
	}
	if len(out) < 40 {
		t.Fatalf("found %d Iter functions in std/iter.nomi; the pattern no longer reads it", len(out))
	}
	return out
}
