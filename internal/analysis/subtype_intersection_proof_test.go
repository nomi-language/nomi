package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A value converts into an intersection of subtypes, and into a declared
// subtype with no rule of its own, when it converts to every member (spec
// §4 *Intersections of subtypes*), each member by any way a value converts
// to one subtype: its type, an ancestor, its range. Each body is
// intersectionSource's, over `even: Even`, and checks only when `even` is
// taken where the intersection is expected.

const intersectionDecls = `subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

subtype Even Int
    when fn n -> Int.remainder(n, 2) == 0
end

subtype Third Int
    when fn n -> Int.remainder(n, 3) == 0
end

subtype SmallEven Even
    when fn n -> n < 100
end

subtype EvenPort Even and Port end

struct Server
    port: Even and Port
end

fn open(port: Even and Port) -> Int
    port
end

fn named(port: EvenPort) -> Int
    port
end

fn three(port: Even and Port and PositiveInt) -> Int
    port
end

fn thirds(port: Even and Port and Third) -> Int
    port
end

`

// portRange leaves the function unless `even` is in Port's range.
const portRange = "    if even < 1 or even > 65535 then return 0\n"

// intersectionSource is intersectionDecls and one function body over the
// parameters even: Even, small: SmallEven, both: EvenPort and n: Int,
// returning an Int.
func intersectionSource(body string) string {
	return intersectionDecls + "fn f(even: Even, small: SmallEven, both: EvenPort, n: Int) -> Int\n" + body + "\nend\n"
}

// expectOnlyErrorWithHelp requires errs to be one error whose message holds
// want and whose help holds help.
func expectOnlyErrorWithHelp(t *testing.T, errs []analysis.TypeError, want, help string) {
	t.Helper()
	expectOnlyError(t, errs, want)
	errs = withoutUnusedBindingErrors(errs)
	if got := strings.Join(errs[0].Hints, "\n"); !strings.Contains(got, help) {
		t.Fatalf("help = %q; want it to hold %q", got, help)
	}
}

// An Even whose range a check narrowed to Port's is an `Even and Port`:
// Even by its type and Port by its range, wherever a value is expected.
func TestSubtypeIntersection_AValueConvertsMemberByMember(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"an argument", portRange + "    open(even)"},
		{"an argument in the branch of a check", "    if even >= 1 and even <= 65535 then open(even) else 0"},
		{"a binding", portRange + "    port: Even and Port = even\n    open(port)"},
		{"a field", portRange + "    Server{port: even}.port"},
		{"a list's element", portRange + "    ports: List<Even and Port> = [even, 2]\n    Iter.count(ports)"},
		{"a map's value", portRange + "    ports: Map<String, Even and Port> = {\"a\" => even}\n    Map.size(ports)"},
		{"a tuple's part", portRange + "    pair: (Even and Port, Int) = (even, 1)\n    pair.second"},
		{"a declared subtype of the members", portRange + "    named(even)"},
		{"the call form of a declared subtype", portRange + "    named(EvenPort(even))"},
		{"three members, two by range", portRange + "    three(even)"},
		{"a member by an ancestor", "    if small < 1 then return 0\n    open(small)"},
		{"a member by the range a declared subtype's parents state", "    three(both)"},
		{"both members by range", "    if n < 1 or n > 65535 then return 0\n    port: Port and PositiveInt = n\n    port"},
		{"in a lambda where the check holds", portRange + "    [1] |> Iter.map(fn _ -> open(even)) |> Iter.sum()"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(intersectionSource(tc.body))
			expectNoStdlibErrors(t, errs)
		})
	}
}

// A function's result converts the same way, as its last expression and
// in a `return`.
func TestSubtypeIntersection_AResultConvertsMemberByMember(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"the last expression", "    if even < 1 or even > 65535 then return 2\n    even"},
		{"a return", "    if even >= 1 and even <= 65535 then return even\n    2"},
		{"a branch beside a literal", "    if even >= 1 and even <= 65535 then even else 2"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(intersectionDecls + "fn f(even: Even) -> Even and Port\n" + tc.body + "\nend\n")
			expectNoStdlibErrors(t, errs)
		})
	}
}

// A member the value is not, by its type or by its range, refuses it, and
// the help names the members its type does not give it when it gives the
// others.
func TestSubtypeIntersection_AMemberTheValueIsNotRefusesIt(t *testing.T) {
	const general = "a value is Even and Port when it is each of them: test it with a pattern for each it is not yet, as in `if value is Even(_) and value is Port(_)`, which narrows it, or pass a subtype below all of them"
	for _, tc := range []struct{ name, body, want, help string }{
		{"no check of the range", "    open(even)",
			"argument 1: expected Even and Port, got Even", "an Even need not be a Port: test it with a pattern for each it is not yet, as in `if value is Port(_)`"},
		{"a range wider than the member's", "    if even < 0 then return 0\n    open(even)",
			"argument 1: expected Even and Port, got Even", "an Even need not be a Port"},
		{"a binding", "    port: Even and Port = even\n    open(port)",
			"expected Even and Port, got Even", "an Even need not be a Port"},
		{"a field", "    Server{port: even}.port",
			"expected Even and Port, got Even", "an Even need not be a Port"},
		{"a declared subtype of the members", "    named(even)",
			"argument 1: expected EvenPort, got Even", "`EvenPort.option_from(...)`, which is `Some` when it is each of Even and Port"},
		{"a third member with a rule of another form", "    thirds(both)",
			"argument 1: expected Even and Port and Third, got EvenPort", "an EvenPort need not be a Third"},
		{"a range that proves one member of two", "    if n < 1 or n > 65535 then return 0\n    open(n)",
			"argument 1: expected Even and Port, got PositiveInt", general},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(intersectionSource(tc.body))
			expectOnlyErrorWithHelp(t, errs, tc.want, tc.help)
		})
	}
}

// The intersection asks each member what the member alone answers. A value
// of a user's subtype of a collection that a check found not empty is
// taken where a std non-empty subtype is expected, so it is taken where an
// intersection with one is; with no check it is taken at neither.
func TestSubtypeIntersection_AMemberAnswersAsItDoesAlone(t *testing.T) {
	const decls = `subtype Short List<Int>
    when fn xs -> Iter.count(xs) < 4
end

fn head(xs: NonEmptyList<Int>) -> Int
    NonEmptyList.first(xs)
end

fn short_head(xs: NonEmptyList<Int> and Short) -> Int
    NonEmptyList.first(xs)
end

`
	for _, tc := range []struct{ name, call, want string }{
		{"the member alone", "head(s)", "argument 1: expected NonEmptyList<Int>, got Short"},
		{"the intersection", "short_head(s)", "argument 1: expected NonEmptyList<Int> and Short, got Short"},
	} {
		t.Run(tc.name+", checked", func(t *testing.T) {
			expectChecks(t, decls+"fn f(s: Short) -> Int\n    if s == [] then return 0\n    "+tc.call+"\nend\n")
		})
		t.Run(tc.name+", not checked", func(t *testing.T) {
			_, errs := checkSourceWithStdlib(decls + "fn f(s: Short) -> Int\n    " + tc.call + "\nend\n")
			expectOnlyError(t, errs, tc.want)
		})
	}
	t.Run("a literal is each member", func(t *testing.T) {
		_, errs := checkSourceWithStdlib(decls + "fn f() -> Int\n    short_head([1, 2])\nend\n")
		expectNoStdlibErrors(t, errs)
	})
}
