package analysis_test

import "testing"

// A value whose range proves a subtype converts to it where the subtype is
// expected (spec §4 *Value ranges*), and so does an argument of a generic
// call whose expected type gives its parameter that subtype: `Some(n)`
// where an `Option<Port>` is expected. Each case is a function over n: Int
// and even: Even whose result type is written.

const seededProofDecls = `subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

subtype Even Int
    when fn n -> Int.remainder(n, 2) == 0
end

struct Server
    port: Port
end

fn wrap<T>(value: T) -> List<T>
    [value]
end

fn pair<A, B>(first: A, second: B) -> (A, B)
    (first, second)
end

`

// portRangeOfN leaves the function unless n is in Port's range.
const portRangeOfN = "    if n < 1 or n > 65535 then return "

func TestSubtypeProof_AGenericCallsArgumentTakesTheExpectedSubtype(t *testing.T) {
	for _, tc := range []struct{ name, result, body string }{
		{"Some", "Option<Port>", portRangeOfN + "None\n    Some(n)"},
		{"Ok", "Result<Port, String>", portRangeOfN + "Err(\"no\")\n    Ok(n)"},
		{"Err", "Result<String, Port>", portRangeOfN + "Ok(\"no\")\n    Err(n)"},
		{"a generic function", "List<Port>", portRangeOfN + "[]\n    wrap(n)"},
		{"one of two parameters", "(Port, String)", portRangeOfN + "(80, \"\")\n    pair(n, \"a\")"},
		{"a named argument", "List<Port>", portRangeOfN + "[]\n    wrap(value: n)"},
		{"a std numeric subtype", "Option<PositiveInt>", "    if n < 1 then return None\n    Some(n)"},
		{"a binding of a literal", "Option<Port>", "    k = 80\n    Some(k)"},
		{"a call's result", "Option<Port>", portRangeOfN + "None\n    Some(Int.min(n, 8080))"},
		{"an intersection, a member by its range", "Option<Even and Port>", "    if even < 1 or even > 65535 then return None\n    Some(even)"},
		{"an annotated binding", "Int", portRangeOfN + "0\n    m: Option<Port> = Some(n)\n    Option.with_default(m, 80)"},
		{"a list that holds something", "Option<NonEmptyList<Int>>", "    xs = [n]\n    Some(xs)"},
		{"beside the positions that already took it", "Server", portRangeOfN + "Server{port: 80}\n    Server{port: n}"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectChecks(t, seededProofDecls+"fn f(n: Int, even: Even) -> "+tc.result+"\n"+tc.body+"\nend\n")
		})
	}
}

// A value its range does not prove is refused as before, with the call's
// own types in the message.
func TestSubtypeProof_AGenericCallsArgumentNeedsTheProof(t *testing.T) {
	for _, tc := range []struct{ name, result, body, want string }{
		{"no check", "Option<Port>", "    Some(n)", "expected Option<Port>, got Option<Int>"},
		{"a range wider than the subtype's", "Option<Port>", "    if n < 1 then return None\n    Some(n)", "expected Option<Port>, got Option<PositiveInt>"},
		{"a rule that is no range", "Option<Even>", "    Some(n)", "expected Option<Even>, got Option<Int>"},
		{"one member of an intersection", "Option<Even and Port>", "    Some(even)", "expected Option<Even and Port>, got Option<Even>"},
		{"Ok", "Result<Port, String>", "    Ok(n)", "expected Result<Port, String>, got Result<Int, _>"},
		// The inner call's expected type is the outer call's to solve, so
		// its argument is typed by its range alone.
		{"a call inside a call", "Option<Option<Port>>", portRangeOfN + "None\n    Some(Some(n))", "expected Option<Option<Port>>, got Option<Option<PositiveInt>>"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(seededProofDecls + "fn f(n: Int, even: Even) -> " + tc.result + "\n" + tc.body + "\nend\n")
			expectOnlyError(t, errs, tc.want)
		})
	}
}
